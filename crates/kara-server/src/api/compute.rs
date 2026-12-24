//! 運算主機的端點。前半給已配對的電腦（憑證），後半給這台的擁有者（一般登入）。
use super::{Body, Q, imports, reviews, uploads};
use crate::{compute::{PairRequest, Paired, SharedPlaylist, SongRef, client::Host, share::{self, Client}}, error::{ApiResult, AppError}, files::{self, Content}, playlists as lists, security::{Auth, Peer}, services::{Download, ImportEvent, active}, state::{App, AppState}};
use axum::{Json, body::Body as Raw, extract::{FromRequestParts, Path, State}, http::{HeaderMap, Method, StatusCode, request::Parts}, response::{IntoResponse, Response, sse::{Event, KeepAlive, Sse}}};
use kara_core::*;
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;

/// 只有連線來源，不看登入。
pub struct From(Peer);
impl FromRequestParts<AppState> for From {
    type Rejection = std::convert::Infallible;
    async fn from_request_parts(p: &mut Parts, app: &AppState) -> Result<Self, Self::Rejection> { Ok(Self(app.cfg.peer(p))) }
}

pub async fn pair(State(app): State<AppState>, From(peer): From, Body(b): Body<PairRequest>) -> ApiResult<(StatusCode, Json<Paired>)> {
    Ok((StatusCode::CREATED, Json(Paired { token: share::pair(&app, &peer, &b.code, &b.name).await? })))
}
/// 對方主動中斷。
pub async fn unpair(State(app): State<AppState>, me: Client) -> ApiResult<StatusCode> { share::revoke(&app, &me.id).await?; Ok(StatusCode::NO_CONTENT) }
pub async fn status(State(app): State<AppState>, _me: Client) -> Json<ComputeStatus> {
    let gpu = app.services.models.hardware().await.ok().and_then(|h| h.gpus.into_iter().next()).map(|g| g.name);
    let queued = app.services.imports.jobs().await.iter().filter(|j| active(j)).count() as u32;
    Json(ComputeStatus { online: true, name: host_name(), version: env!("CARGO_PKG_VERSION").into(), gpu, queued, error: None })
}
fn host_name() -> String { std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).ok().filter(|n| !n.is_empty()).unwrap_or_else(|| PRODUCT_NAME.into()) }

/// 送出去之前拿掉和這台有關的內容。
/// 要核對的內容由對方的使用者回答，這台只轉交。
async fn shown(app: &App, mut j: ImportJob) -> ImportJob { (j.requested_by, j.host) = (None, None); j.review = app.services.imports.review(&j.id).await; j }
#[derive(serde::Deserialize)]
pub struct Key { key: String }
pub async fn submit(State(app): State<AppState>, me: Client, Q(k): Q<Key>, Body(mut r): Body<ImportRequest>) -> ApiResult<(StatusCode, Json<ImportJob>)> {
    let mut upload = None;
    match &r.source {
        // 和這台的訪客相同：只能是已知網站，不能藉此連到這台的內部網路。
        ImportSource::Url { url } => {
            if !app.settings().features.online_import { return Err(AppError::disabled("online_import")); }
            imports::check_url(url)?;
            if !imports::known_site(url) { return Err(AppError::forbidden("only known video sites are allowed")); }
        }
        ImportSource::File { .. } => return Err(AppError::forbidden("files on this computer cannot be imported")),
        ImportSource::Upload { upload_id } => {
            uploads::open(&app, &me.owner(), upload_id)?;
            let p = uploads::find(&app, upload_id, false)?;
            upload = Some(upload_id.clone());
            r.source = ImportSource::File { path: p.to_string_lossy().into_owned() };
        }
    }
    imports::tidy(&mut r)?;
    (r.enqueue_room, r.playlist_id) = (None, None);
    // 一次性的歌不會出現在曲庫，並由曲庫清理刪除。
    r.temporary = r.temporary || !me.config.keep;
    let j = share::submit(&app, &me, k.key, r, upload).await?;
    Ok((StatusCode::ACCEPTED, Json(shown(&app, j).await)))
}
/// 對方的使用者核對過了。
pub async fn confirm(State(app): State<AppState>, me: Client, Path(id): Path<String>, Body(c): Body<ConfirmRequest>) -> ApiResult<(StatusCode, Json<ImportJob>)> {
    share::job(&app, &me, &id).await?;
    let j = reviews::apply(&app, &id, c).await?;
    if j.id != id { share::register(&app, &me, &j.id, &j.id, None).await?; }
    Ok((StatusCode::ACCEPTED, Json(shown(&app, j).await)))
}
pub async fn search(State(app): State<AppState>, me: Client, Path(id): Path<String>, Body(s): Body<LyricSearch>) -> ApiResult<Json<LyricSearchResult>> {
    share::job(&app, &me, &id).await?;
    app.limiter.check(&format!("lyrics:{}", me.id), 60, 60.0)?;
    Ok(Json(reviews::look_up(&app, &id, s).await?))
}
pub async fn job(State(app): State<AppState>, me: Client, Path(id): Path<String>) -> ApiResult<Json<ImportJob>> { let j = share::job(&app, &me, &id).await?; Ok(Json(shown(&app, j).await)) }
pub async fn cancel(State(app): State<AppState>, me: Client, Path(id): Path<String>) -> ApiResult<StatusCode> {
    if active(&share::job(&app, &me, &id).await?) { app.services.imports.cancel(&id).await?; }
    Ok(StatusCode::NO_CONTENT)
}
pub async fn info(State(app): State<AppState>, me: Client, Path(id): Path<String>, Body(b): Body<imports::Info>) -> ApiResult<(StatusCode, Json<ImportJob>)> {
    share::job(&app, &me, &id).await?;
    let j = app.services.imports.set_info(&id, b.check()?).await?;
    // 完成的歌會另開一個工作來重做歌詞，也算這台電腦的。
    if j.id != id { share::register(&app, &me, &j.id, &j.id, None).await?; }
    Ok((StatusCode::ACCEPTED, Json(shown(&app, j).await)))
}
/// 缺少模型時的處理方式。配對的電腦不能讓這台下載東西。
pub async fn answer_models(State(app): State<AppState>, me: Client, Path(id): Path<String>, Body(b): Body<imports::Models>) -> ApiResult<(StatusCode, Json<ImportJob>)> {
    share::job(&app, &me, &id).await?;
    if b.answer == ModelAnswer::Download || b.all { return Err(AppError::forbidden("models on this computer are installed by its owner")); }
    let j = app.services.imports.answer_models(&id, b.answer, false).await?;
    Ok((StatusCode::ACCEPTED, Json(shown(&app, j).await)))
}
/// 進度。每次連線都先送目前的完整狀態，所以斷線後重連就能接上。
pub async fn events(State(app): State<AppState>, me: Client, Path(id): Path<String>) -> ApiResult<Response> {
    // 先訂閱再讀狀態，中間的變化才不會漏掉。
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
    let s = futures_util::stream::unfold(out, |mut out| async move { let j = out.recv().await?; Some((Event::default().json_data(&j), out)) });
    Ok(Sse::new(s).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))).into_response())
}
fn send((f, etag): (Download, String), method: &Method, headers: &HeaderMap) -> Response {
    let c = Content { len: f.bytes, etag, modified: None, mime: "application/octet-stream", cache: "private, no-cache", download: Some(&f.name) };
    match files::plan(method, headers, c) { Ok((status, h, start, size)) => (status, h, Raw::from_stream((f.open)(start, start + size))).into_response(), Err(r) => r }
}
pub async fn job_archive(State(app): State<AppState>, me: Client, Path(id): Path<String>, method: Method, headers: HeaderMap) -> ApiResult<Response> {
    let j = share::job(&app, &me, &id).await?;
    let song = j.song_id.filter(|_| j.state == JobState::Done).ok_or_else(|| AppError::conflict("import is not finished"))?;
    Ok(send(share::archive(&app, &song).await?, &method, &headers))
}
pub async fn song_archive(State(app): State<AppState>, me: Client, Path(id): Path<String>, method: Method, headers: HeaderMap) -> ApiResult<Response> {
    share::may_download(&app, &me, &id).await?;
    Ok(send(share::archive(&app, &id).await?, &method, &headers))
}
pub async fn playlists(State(app): State<AppState>, me: Client) -> ApiResult<Json<Vec<SharedPlaylist>>> {
    let v = app.db.read(move |c| share::playlists(c, &me.config)).await?;
    Ok(Json(v.into_iter().map(|l| SharedPlaylist { count: share::songs(&l).len() as u32, id: l.id, name: l.name }).collect()))
}
pub async fn playlist_songs(State(app): State<AppState>, me: Client, Path(id): Path<String>) -> ApiResult<Json<Vec<SongRef>>> {
    if !me.config.playlists.contains(&id) { return Err(AppError::not_found("playlist")); }
    Ok(Json(share::songs(&app.db.read(move |c| lists::get(c, &id)).await?)))
}
pub async fn new_upload(State(app): State<AppState>, me: Client, Body(b): Body<uploads::New>) -> ApiResult<(StatusCode, Json<uploads::Status>)> {
    app.limiter.check(&format!("upload:{}", me.id), 300, 600.0)?;
    if uploads::is_archive(b.name.as_ref()) { return Err(AppError::invalid("audio or video files only")); }
    Ok((StatusCode::CREATED, Json(uploads::begin(&app, me.owner(), Role::Member, b)?)))
}
pub async fn get_upload(State(app): State<AppState>, me: Client, Path(id): Path<String>) -> ApiResult<Json<uploads::Status>> { Ok(Json(uploads::state(&app, &me.owner(), &id)?)) }
pub async fn put_upload(State(app): State<AppState>, me: Client, Path(id): Path<String>, Q(at): Q<uploads::At>, body: Raw) -> ApiResult<Json<uploads::Status>> { Ok(Json(uploads::write(&app, &me.owner(), &id, at, body).await?)) }

// ── 擁有者：這台交給別台處理 ──

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairWith { url: String, code: String }
pub async fn connect(State(app): State<AppState>, auth: Auth, Body(b): Body<PairWith>) -> ApiResult<Json<ComputeStatus>> {
    let me = auth.owner()?;
    app.limiter.check(&format!("compute:{}", me.id), 20, 600.0)?;
    let (url, token) = Host::pair(&b.url, &b.code, &host_name()).await?;
    let new = Host::open(&url, &token).await?;
    let saved: ApiResult<_> = async {
        let st: ComputeStatus = new.get("/status").await?;
        let _guard = app.settings_lock.lock().await;
        app.save_mics();
        let mut s = (*app.settings()).clone();
        let old = s.models.compute_host.replace(ComputeHost { url: url.clone(), name: crate::util::clean_text(&st.name, 60), prefer: s.models.compute_host.as_ref().is_some_and(|h| h.prefer), token: token.clone() });
        app.apply_settings(s).await?;
        Ok((st, old))
    }.await;
    match saved {
        Ok((st, old)) => { if let Some(o) = old { forget(&app, o); } Ok(Json(st)) }
        // 沒有存下來的憑證不要留在對方那裡。
        Err(e) => { let _ = new.unpair().await; Err(e) }
    }
}
/// 在背景撤銷對方那裡的憑證；連不上就算了，對方仍可自己撤銷。
fn forget(app: &AppState, h: ComputeHost) { app.spawn(async move { if let Ok(c) = Host::of(&h).await { let _ = c.unpair().await; } }); }
pub async fn host(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Option<ComputeStatus>>> {
    auth.owner()?;
    let Some(h) = app.remote.host() else { return Ok(Json(None)) };
    let r = async { tokio::time::timeout(Duration::from_secs(12), Host::of(&h).await?.get::<ComputeStatus>("/status")).await.unwrap_or_else(|_| Err(ApiError::new(ErrorCode::Offline, "no answer"))) }.await;
    Ok(Json(Some(r.unwrap_or_else(|e| ComputeStatus { online: false, name: h.name, version: String::new(), gpu: None, queued: 0, error: Some(e) }))))
}
pub async fn disconnect(State(app): State<AppState>, auth: Auth) -> ApiResult<StatusCode> {
    auth.owner()?;
    let _guard = app.settings_lock.lock().await;
    app.save_mics();
    let mut s = (*app.settings()).clone();
    if let Some(h) = s.models.compute_host.take() { app.apply_settings(s).await?; forget(&app, h); }
    Ok(StatusCode::NO_CONTENT)
}
pub async fn host_playlists(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Vec<ComputePlaylist>>> { auth.owner()?; Ok(Json(app.remote.host_playlists().await?)) }
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choose { playlist_ids: Vec<Id> }
pub async fn start_sync(State(app): State<AppState>, auth: Auth, Body(b): Body<Choose>) -> ApiResult<(StatusCode, Json<ComputeSync>)> { let me = auth.owner()?.id.clone(); Ok((StatusCode::ACCEPTED, Json(app.remote.start_sync(b.playlist_ids, me).await?))) }
pub async fn sync(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Option<ComputeSync>>> { auth.owner()?; Ok(Json(app.remote.sync_state())) }
pub async fn stop_sync(State(app): State<AppState>, auth: Auth) -> ApiResult<StatusCode> { auth.owner()?; app.remote.stop_sync().await; Ok(StatusCode::NO_CONTENT) }

// ── 擁有者：這台替別台處理 ──

pub async fn share(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<ComputeShare>> { auth.owner()?; Ok(Json(share::view(&app).await?)) }
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharePatch { enabled: Option<bool>, keep: Option<bool>, playlists: Option<Vec<Id>> }
pub async fn patch_share(State(app): State<AppState>, auth: Auth, Body(p): Body<SharePatch>) -> ApiResult<Json<ComputeShare>> {
    let me = auth.owner()?.clone();
    let off = p.enabled == Some(false);
    app.db.write(move |c| {
        let mut v = share::config(c)?;
        if let Some(e) = p.enabled { v.enabled = e; }
        if let Some(k) = p.keep { v.keep = k; }
        if let Some(l) = p.playlists {
            if l.len() > 200 { return Err(AppError::invalid("too many playlists")); }
            // 別人的私人歌單不能開放出去。
            for id in &l { if !lists::can_view(&lists::get_head(c, id)?, Some(&me)) { return Err(AppError::not_found("playlist")); } }
            v.playlists = l;
        }
        share::set_config(c, &v)
    }).await?;
    if off { share::drop_code(&app); for h in share::hashes(&app).await? { let _ = app.revoked.send(h); } }
    view(&app).await
}
async fn view(app: &App) -> ApiResult<Json<ComputeShare>> { Ok(Json(share::view(app).await?)) }
pub async fn new_code(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<ComputeShare>> { auth.owner()?; share::new_code(&app).await?; view(&app).await }
pub async fn revoke(State(app): State<AppState>, auth: Auth, Path(id): Path<String>) -> ApiResult<Json<ComputeShare>> { auth.owner()?; share::revoke(&app, &id).await?; view(&app).await }
