use super::{Body, Q, uploads};
use crate::{
    error::{ApiResult, AppError},
    library, music_servers,
    security::{Auth, is_private},
    services::{RetryAs, SongInfo},
    state::{App, AppState},
    util::{clean_text, new_id, now_ms},
};
use axum::{
    Json,
    body::Bytes,
    extract::{Multipart, Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use kara_core::*;
use kara_media::sources::servers::is_address;
use std::path::{Path as FsPath, PathBuf};

const MAX_BATCH: usize = 200;
const MEDIA: [&str; 22] = [
    "mp3", "flac", "wav", "m4a", "aac", "ogg", "opus", "wma", "aiff", "aif", "ape", "alac", "mp4",
    "mkv", "webm", "mov", "avi", "m4v", "ts", "flv", "mka", "weba",
];

fn allows(l: PartyLevel, me: &Profile) -> bool {
    match l {
        PartyLevel::Owner => me.role == Role::Owner,
        PartyLevel::Members => me.role != Role::Guest,
        PartyLevel::Everyone => true,
    }
}
/// Can keep songs in the library: import, or keep one-time requests.
pub fn may_keep(app: &App, me: &Profile) -> bool {
    allows(app.settings().party.can_import, me)
}
/// Can add new songs, at least as one-time requests. Actions that keep songs in the library are
/// checked separately with [`can_keep`].
pub fn can_import<'a>(app: &App, auth: &'a Auth) -> ApiResult<&'a Profile> {
    let me = auth.login()?;
    if allows(app.settings().party.can_once, me) || may_keep(app, me) {
        Ok(me)
    } else {
        Err(AppError::forbidden("you cannot import songs here"))
    }
}
pub fn can_keep<'a>(app: &App, auth: &'a Auth) -> ApiResult<&'a Profile> {
    let me = auth.login()?;
    if may_keep(app, me) {
        Ok(me)
    } else {
        Err(AppError::forbidden("you can only add songs for one time"))
    }
}
/// When not downloaded yet, tells which website it is from the URL.
fn site(app: &App, url: &str) -> Platform {
    if is_address(url) {
        music_servers::of(&app.cfg.data_dir, url).map_or(Platform::Other, |s| s.kind.platform())
    } else if url.contains("bilibili.com") || url.contains("b23.tv") {
        Platform::Bilibili
    } else {
        Platform::Youtube
    }
}
/// Limits guests only: a member adding a whole folder at once is normal use.
pub fn limit(app: &App, me: &Profile, what: &str, per_10_min: u32) -> ApiResult<()> {
    if me.role == Role::Guest {
        app.limiter.check(&format!("{what}:{}", me.id), per_10_min, 600.0)
    } else {
        Ok(())
    }
}
pub fn is_media(p: &FsPath) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| MEDIA.contains(&e.to_ascii_lowercase().as_str()))
}

#[derive(serde::Deserialize)]
pub struct Search {
    q: String,
    platform: Option<Platform>,
    server: Option<Id>,
    limit: Option<usize>,
}
pub async fn search(
    State(app): State<AppState>,
    auth: Auth,
    Q(s): Q<Search>,
) -> ApiResult<Json<Vec<SearchHit>>> {
    let me = can_import(&app, &auth)?;
    if !app.settings().features.online_import {
        return Err(AppError::disabled("online_import"));
    }
    // Friends in the same home look like one address from outside, so count by account; addresses
    // have a separate, looser total.
    app.limiter.check(&format!("search:id:{}", me.id), 30, 60.0)?;
    if !auth.peer.local {
        app.limiter.check(&format!("search:{}", auth.peer.key()), 300, 60.0)?;
    }
    let q = clean_text(&s.q, 200);
    if q.is_empty() {
        return Ok(Json(vec![]));
    }
    let limit = s.limit.unwrap_or(20).clamp(1, 50);
    let hits = match &s.server {
        Some(id) => app.services.search.search_server(id, &q, limit).await?,
        None => app.services.search.search(&q, s.platform, limit).await?,
    };
    Ok(Json(have(&app, hits).await?))
}

/// Anyone but the owner can only import from these sites: other sites might redirect to the
/// internal network.
pub fn known_site(u: &str) -> bool {
    let Ok(u) = url::Url::parse(u.trim()) else { return false };
    let Some(url::Host::Domain(h)) = u.host() else { return false };
    ["youtube.com", "youtu.be", "youtube-nocookie.com", "bilibili.com", "b23.tv"]
        .iter()
        .any(|d| h == *d || h.strip_suffix(d).is_some_and(|r| r.ends_with('.')))
}
/// A local file specified by the owner. Returns the real path after resolving links, which is used
/// from then on, so the checked file cannot be swapped.
async fn local_file(path: &str) -> ApiResult<PathBuf> {
    // `\\.\` and `\\?\` are device paths, not ordinary files.
    if path.starts_with(r"\\.\") || path.starts_with(r"\\?\") || path.contains('\0') {
        return Err(AppError::invalid("path is not allowed"));
    }
    let p = PathBuf::from(path);
    if !p.is_absolute() {
        return Err(AppError::invalid("path must be absolute"));
    }
    let real = tokio::fs::canonicalize(&p).await.map_err(|_| AppError::not_found("file"))?;
    if !real.is_file() {
        return Err(AppError::not_found("file"));
    }
    if !is_media(&p) || !is_media(&real) {
        return Err(AppError::new(ErrorCode::UnsupportedFormat, "unsupported file type"));
    }
    // Windows canonicalize adds `\\?\`, which tools such as ffmpeg do not always recognize.
    let plain = real.to_str().map(|s| match s.strip_prefix(r"\\?\UNC\") {
        Some(x) => format!(r"\\{x}"),
        None => s.strip_prefix(r"\\?\").unwrap_or(s).to_string(),
    });
    Ok(plain.map(PathBuf::from).unwrap_or(real))
}

pub fn check_url(u: &str) -> ApiResult<()> {
    let u = url::Url::parse(u.trim()).map_err(|_| AppError::invalid("not a valid URL"))?;
    // Do not let users read internal network services through the server.
    let inside = match u.host() {
        Some(url::Host::Domain(d)) => {
            d == "localhost"
                || d.ends_with(".localhost")
                || d.ends_with(".local")
                || d.ends_with(".internal")
                || !d.contains('.')
        }
        Some(url::Host::Ipv4(i)) => is_private(i.into()) || i.is_unspecified(),
        Some(url::Host::Ipv6(i)) => is_private(i.into()) || i.is_unspecified(),
        None => true,
    };
    if !matches!(u.scheme(), "http" | "https")
        || inside
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return Err(AppError::invalid("URL is not allowed"));
    }
    Ok(())
}
pub async fn create(
    State(app): State<AppState>,
    auth: Auth,
    Body(r): Body<ImportRequest>,
) -> ApiResult<(StatusCode, Json<ImportJob>)> {
    limit(&app, can_import(&app, &auth)?, "import", 60)?;
    Ok((StatusCode::ACCEPTED, Json(submit(&app, &auth, r).await?)))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    items: Vec<ImportRequest>,
    playlist_id: Option<Id>,
}
/// Imports several songs at once. A song that cannot start is returned as a failed job and does not
/// affect the others.
pub async fn batch(
    State(app): State<AppState>,
    auth: Auth,
    Body(b): Body<Batch>,
) -> ApiResult<(StatusCode, Json<Vec<ImportJob>>)> {
    let me = can_import(&app, &auth)?;
    limit(&app, me, "batch", 10)?;
    if b.items.is_empty() || b.items.len() > MAX_BATCH {
        return Err(AppError::invalid(format!("choose 1-{MAX_BATCH} songs")));
    }
    if let Some(n) = app.settings().party.list_limit(Some(me))
        && b.items.iter().filter(|r| r.enqueue_room.is_some()).count() > n as usize
    {
        return Err(AppError::invalid(format!("add up to {n} songs to the queue at once")));
    }
    if let Some(l) = &b.playlist_id {
        super::playlists::check_edit(&app, &auth, l).await?;
    }
    let mut out = vec![];
    for mut r in b.items {
        // Each song counts toward the single-song import limit, or guests could fill up the
        // processing order with batches.
        let allowed = limit(&app, me, "import", 60);
        if b.playlist_id.is_some() {
            r.playlist_id = b.playlist_id.clone();
        }
        let (title, artist, mode, temporary) = (
            r.title.clone().unwrap_or_default(),
            r.artist.clone().unwrap_or_default(),
            r.mode,
            r.temporary,
        );
        let made = match allowed {
            Ok(()) => submit(&app, &auth, r).await,
            Err(e) => Err(e),
        };
        out.push(match made {
            Ok(j) => j,
            Err(e) => ImportJob {
                id: new_id(),
                library_song: None,
                review: None,
                needs_models: None,
                gpu: None,
                notes: vec![],
                song_id: None,
                title,
                artist,
                thumbnail: None,
                state: JobState::Failed,
                mode,
                temporary,
                host: None,
                needs_info: None,
                for_room: false,
                asks_name: None,
                stages: vec![],
                progress: 0.0,
                eta_ms: None,
                error: Some(e.0),
                requested_by: Some(me.id.clone()),
                created_at: now_ms(),
                finished_at: Some(now_ms()),
            },
        });
    }
    Ok((StatusCode::ACCEPTED, Json(out)))
}
#[derive(serde::Deserialize)]
pub struct Text {
    text: String,
}
#[derive(serde::Deserialize)]
pub struct Detail {
    #[serde(default)]
    detail: bool,
}
/// Finds links in text and expands playlists. `?detail=true` adds the result of each link and any
/// truncation.
pub async fn resolve(
    State(app): State<AppState>,
    auth: Auth,
    Q(d): Q<Detail>,
    Body(b): Body<Text>,
) -> ApiResult<Response> {
    let me = can_import(&app, &auth)?;
    if !app.settings().features.online_import {
        return Err(AppError::disabled("online_import"));
    }
    app.limiter.check(&format!("resolve:{}", me.id), 20, 60.0)?;
    if b.text.len() > 256 * 1024 {
        return Err(AppError::invalid("text is too long"));
    }
    let all = kara_media::sources::find_links(&b.text);
    if all.is_empty() {
        return Err(AppError::invalid("no links found"));
    }
    // Same rule as import: other sites are for the owner only. Entries without https:// can only be
    // known sites or BV ids.
    let allowed: Vec<String> = all
        .into_iter()
        .filter(|u| {
            !u.contains("://")
                || known_site(u)
                || is_address(u)
                || (me.role == Role::Owner && check_url(u).is_ok())
        })
        .collect();
    if allowed.is_empty() {
        return Err(AppError::forbidden("only the owner can import from other sites"));
    }
    let mut r = app.services.search.resolve(&allowed.join("\n")).await?;
    // When everything fails, return the reason instead of an empty list.
    if !d.detail
        && r.hits.is_empty()
        && let Some(e) = r.links.iter().find_map(|l| l.error.clone())
    {
        return Err(AppError(e));
    }
    r.hits = have(&app, r.hits).await?;
    Ok(if d.detail { Json(r).into_response() } else { Json(r.hits).into_response() })
}
/// Marks the songs already in the library.
async fn have(app: &App, mut hits: Vec<SearchHit>) -> ApiResult<Vec<SearchHit>> {
    app.db
        .read(move |c| {
            for h in &mut hits {
                h.song_id = library::by_source(c, h.platform, &h.external_id)?
                    .filter(|i| library::get(c, i).is_ok_and(|s| s.is_some_and(|s| s.confirmed)));
            }
            Ok(hits)
        })
        .await
}
/// Tidies up the title and artist filled in by the user.
pub fn tidy(r: &mut ImportRequest) -> ApiResult<()> {
    for t in [&mut r.title, &mut r.artist] {
        *t = t.take().map(|t| clean_text(&t, 300)).filter(|t| !t.is_empty());
    }
    library::check_lyrics(r.lyrics.as_deref().unwrap_or(""))?;
    Ok(())
}
/// Requesting automatically after import follows the same rules as requesting by hand: the person
/// must be in the room, and the queue lock and per-person limit apply.
fn room_for(
    app: &AppState,
    auth: &Auth,
    me: &Profile,
    id: &str,
) -> ApiResult<std::sync::Arc<crate::rooms::RoomCell>> {
    let cell = if id == "local" { Some(app.rooms.local().clone()) } else { app.rooms.by_id(id) };
    let absent = || AppError::forbidden("join the room first");
    let cell = cell.ok_or_else(absent)?;
    {
        let (g, ctx) = (cell.lock(), app.ctx());
        let member = g.present(&me.id).map(|m| m.id.as_str());
        if member.is_none() && !auth.peer.local {
            return Err(absent());
        }
        g.may_queue(member, auth.peer.local, Some(me), 0, &ctx)?;
    }
    Ok(cell)
}
/// Checks the request, submits the job, and records the room and playlist to add to when it
/// finishes.
async fn submit(app: &AppState, auth: &Auth, mut r: ImportRequest) -> ApiResult<ImportJob> {
    let me = can_import(app, auth)?;
    let mut upload = None;
    match &r.source {
        ImportSource::Url { url } => {
            if !app.settings().features.online_import {
                return Err(AppError::disabled("online_import"));
            }
            if is_address(url) {
                music_servers::of(&app.cfg.data_dir, url)?;
            } else {
                check_url(url)?;
                if me.role != Role::Owner && !known_site(url) {
                    return Err(AppError::forbidden("only the owner can import from other sites"));
                }
            }
        }
        ImportSource::File { path } => {
            if me.role != Role::Owner {
                return Err(AppError::forbidden("only the owner can import files on the server"));
            }
            let p = local_file(path).await?;
            r.source = ImportSource::File { path: p.to_string_lossy().into_owned() };
        }
        ImportSource::Upload { upload_id } => {
            let p = uploads::own(app, &me.id, upload_id, false)?;
            upload = Some(upload_id.clone());
            if r.title.is_none() {
                r.title = p.file_stem().and_then(|s| s.to_str()).map(|s| clean_text(s, 300));
            }
            r.source = ImportSource::File { path: p.to_string_lossy().into_owned() };
        }
        ImportSource::Library { .. } => {}
    }
    tidy(&mut r)?;
    let party = app.settings().party.clone();
    if let ImportSource::Library { song_id } = &r.source {
        let i = song_id.clone();
        if let Some(s) = app.db.read(move |c| library::get(c, &i)).await? {
            party.check_length(Some(me), s.duration_ms)?;
        }
    }
    // For other sources it is known only after reading the video or file information, so the import
    // program checks before downloading.
    r.max_minutes = party.song_limit(Some(me));
    r.again = false;
    let room = match r.enqueue_room.take() {
        Some(id) => Some(room_for(app, auth, me, &id)?),
        None => None,
    };
    r.for_room = room.is_some();
    let list = r.playlist_id.take();
    if let Some(l) = &list {
        super::playlists::check_edit(app, auth, l).await?;
    }
    // Putting it in a playlist means it is to be kept.
    if list.is_some() {
        r.temporary = false;
    }
    if !r.temporary {
        can_keep(app, auth)?;
    }
    // When the host is set to run no models, all new songs are the same.
    if app.settings().import.mode == ImportMode::Simple {
        r.mode = ImportMode::Simple;
    }
    // These three are only used by the queue and do not need to be handed to the processing
    // computer.
    let (ms, shown) = (
        r.duration_ms.take().filter(|_| room.is_some()).unwrap_or(0),
        r.shown_title
            .take()
            .map(|t| clean_text(&t, 300))
            .filter(|t| !t.is_empty() && r.title.is_none()),
    );
    let keep = r.keep.take().unwrap_or(false) && r.temporary && may_keep(app, me);
    if room.is_some() {
        party.check_length(Some(me), ms)?;
    }
    let url = match &r.source {
        ImportSource::Url { url } => Some(url.clone()),
        _ => None,
    };
    let job = app.services.imports.submit(r, Some(me.id.clone())).await?;
    if let Some(u) = upload {
        app.job_uploads.lock().unwrap_or_else(|e| e.into_inner()).insert(job.id.clone(), u);
        // A job that finished before it was recorded sends no more events.
        if find(app, &job.id).await.is_ok_and(|j| j.state == JobState::Done) {
            uploads::used(app, &job.id).await;
        }
    }
    if let Some(l) = list {
        let (j, by, id) = (job.clone(), me.id.clone(), l.clone());
        app.list_jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(job.id.clone(), (job.song_id.clone(), job.state));
        app.db.write(move |c| crate::playlists::add_job(c, &id, &j, &by)).await?;
        // A job that changed before it was recorded does not send the event again, so apply the
        // current state directly.
        if let Ok(now) = find(app, &job.id).await {
            app.db.write(move |c| crate::playlists::job_changed(c, &now)).await?;
        }
        app.playlist_changed(&l);
    }
    if let Some(room) = room {
        let member = room.lock().present(&me.id).cloned();
        let mut song = Song { duration_ms: ms, ..crate::events::unknown_song(&job) };
        if let Some(t) = shown.filter(|_| job.song_id.is_none()) {
            song.title = t;
        }
        if let Some(u) = &url {
            (song.source.platform, song.source.url) = (site(app, u), url.clone());
        }
        if let Err(e) = app
            .reserve(
                &room,
                member.as_ref(),
                Some(me.clone()),
                auth.peer.local,
                &job,
                song,
                crate::state::Wish { keep, ..Default::default() },
            )
            .await
        {
            // No need for jobs that exist only for this request.
            if job.temporary && !app.waiting().contains_key(&job.id) {
                let _ = app.services.imports.cancel(&job.id).await;
            }
            return Err(e);
        }
    }
    Ok(job)
}
pub(super) async fn find(app: &App, id: &str) -> ApiResult<ImportJob> {
    app.services
        .imports
        .jobs()
        .await
        .into_iter()
        .find(|j| j.id == id)
        .ok_or_else(|| AppError::not_found("import"))
}
fn may_edit(auth: &Auth, j: &ImportJob) -> ApiResult<()> {
    let me = auth.login()?;
    if me.role != Role::Guest || j.requested_by.as_ref() == Some(&me.id) {
        Ok(())
    } else {
        Err(AppError::forbidden("not your import"))
    }
}
pub async fn list(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Vec<ImportJob>>> {
    auth.reader()?;
    let me = auth.profile.as_ref();
    let mut v = app.services.imports.jobs().await;
    for j in &mut v {
        super::reviews::hide(me, j);
    }
    v.sort_by(|a, b| b.created_at.total_cmp(&a.created_at));
    Ok(Json(v))
}
pub async fn get(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<ImportJob>> {
    auth.reader()?;
    let me = auth.profile.as_ref();
    let mut j = find(&app, &id).await?;
    super::reviews::hide(me, &mut j);
    Ok(Json(j))
}
pub async fn cancel(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let j = find(&app, &id).await?;
    may_edit(&auth, &j)?;
    if super::reviews::discard(&app, &auth, &j).await? {
        app.services.imports.discard(&id).await?;
        if let Some(s) = &j.song_id {
            super::songs::forget_missing(&app, s).await?;
        }
    } else {
        app.services.imports.cancel(&id).await?;
    }
    app.waiting().remove(&id);
    app.save_waiting().await;
    crate::events::drop_places(&app, &id);
    Ok(StatusCode::NO_CONTENT)
}
/// The body may be omitted.
pub async fn retry(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<ImportJob>)> {
    let j = find(&app, &id).await?;
    may_edit(&auth, &j)?;
    limit(&app, auth.login()?, "answer", 60)?;
    super::reviews::again(&app, auth.login()?, &j).await?;
    let r: RetryAs = if body.is_empty() {
        RetryAs::default()
    } else {
        serde_json::from_slice(&body).map_err(|e| AppError::invalid(e.to_string()))?
    };
    // The rules or the person retrying may differ from the first time.
    let r = RetryAs { max_minutes: app.settings().party.song_limit(auth.profile.as_ref()), ..r };
    Ok((StatusCode::ACCEPTED, Json(app.services.imports.retry(&id, r).await?)))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Models {
    pub answer: ModelAnswer,
    #[serde(default)]
    pub all: bool,
}
/// Answers what to do when models are missing. Downloading, like `POST /models/install`, can only
/// be decided by the owner, and includes only the items this job lists.
pub async fn answer_models(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Body(b): Body<Models>,
) -> ApiResult<(StatusCode, Json<ImportJob>)> {
    let download = b.answer == ModelAnswer::Download;
    if download {
        auth.owner()?;
    } else if b.all {
        auth.member()?;
    }
    if download && b.all {
        return Err(AppError::invalid("a download is confirmed for one song at a time"));
    }
    may_edit(&auth, &find(&app, &id).await?)?;
    Ok((
        StatusCode::ACCEPTED,
        Json(app.services.imports.answer_models(&id, b.answer, b.all).await?),
    ))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Info {
    #[serde(default)]
    dismiss: bool,
    title: Option<String>,
    artist: Option<String>,
    lang: Option<Lang>,
    lyrics: Option<String>,
}
impl Info {
    pub fn check(self) -> ApiResult<Option<SongInfo>> {
        if self.dismiss {
            return Ok(None);
        }
        let title = clean_text(self.title.as_deref().unwrap_or(""), 300);
        if title.is_empty() {
            return Err(AppError::invalid("title is required"));
        }
        library::check_lyrics(self.lyrics.as_deref().unwrap_or(""))?;
        Ok(Some(SongInfo {
            title,
            artist: clean_text(self.artist.as_deref().unwrap_or(""), 300),
            lang: self.lang,
            lyrics: self.lyrics.filter(|l| !l.trim().is_empty()),
        }))
    }
}
/// Fills in the song information, then searches for lyrics and aligns again; `dismiss` keeps things
/// as they are.
pub async fn info(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Body(b): Body<Info>,
) -> ApiResult<(StatusCode, Json<ImportJob>)> {
    let j = find(&app, &id).await?;
    may_edit(&auth, &j)?;
    limit(&app, auth.login()?, "answer", 60)?;
    super::reviews::unsettled(&app, auth.login()?, &j).await?;
    Ok((StatusCode::ACCEPTED, Json(app.services.imports.set_info(&id, b.check()?).await?)))
}

#[derive(serde::Serialize)]
pub struct Uploaded {
    upload_id: Id,
    name: String,
}
/// Keeps only safe characters in the file name; the extension must be a media format.
pub fn safe_name(name: &str) -> ApiResult<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String =
        base.chars().filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c)).collect();
    let clean = clean.trim_matches(['.', ' ']);
    let (stem, ext) = clean
        .rsplit_once('.')
        .ok_or_else(|| AppError::new(ErrorCode::UnsupportedFormat, "file has no extension"))?;
    let ext = ext.to_ascii_lowercase();
    if !MEDIA.contains(&ext.as_str()) && ext != "kara" {
        return Err(AppError::new(ErrorCode::UnsupportedFormat, "unsupported file type"));
    }
    let stem: String = stem.trim().chars().take(80).collect();
    // Avoid Windows reserved names (CON, NUL…) by adding a prefix.
    let reserved = ["con", "prn", "aux", "nul"].contains(&stem.to_ascii_lowercase().as_str())
        || (stem.len() == 4
            && (stem.to_ascii_lowercase().starts_with("com")
                || stem.to_ascii_lowercase().starts_with("lpt")));
    Ok(format!("{}{}.{ext}", if stem.is_empty() || reserved { "audio" } else { "" }, stem))
}
pub async fn upload(
    State(app): State<AppState>,
    auth: Auth,
    headers: HeaderMap,
    mut form: Multipart,
) -> ApiResult<(StatusCode, Json<Uploaded>)> {
    let me = can_import(&app, &auth)?;
    limit(&app, me, "upload", 60)?;
    let bad = |e: axum::extract::multipart::MultipartError| AppError::invalid(e.body_text());
    // Length of the whole request, a few hundred bytes more than the file.
    let announced = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|n| *n > 0);
    while let Some(field) = form.next_field().await.map_err(bad)? {
        if field.name() != Some("file") {
            continue;
        }
        let name = safe_name(field.file_name().unwrap_or(""))?;
        let body = field.map(|c| c.map_err(bad));
        let id = uploads::whole(
            &app,
            me.id.clone(),
            me.role,
            name.clone(),
            uploads::limit(&name),
            announced,
            body,
        )
        .await?;
        return Ok((StatusCode::CREATED, Json(Uploaded { upload_id: id, name })));
    }
    Err(AppError::invalid("missing form field \"file\""))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upload_names() {
        assert_eq!(safe_name("../../etc/我的歌.MP3").unwrap(), "我的歌.mp3");
        assert_eq!(safe_name("C:\\a\\b:c.flac").unwrap(), "bc.flac");
        assert_eq!(safe_name("CON.wav").unwrap(), "audioCON.wav");
        assert!(safe_name("x.exe").is_err() && safe_name("noext").is_err());
    }
    #[test]
    fn urls() {
        assert!(check_url("https://www.youtube.com/watch?v=x").is_ok());
        for u in [
            "http://127.0.0.1/a",
            "http://localhost/a",
            "file:///etc/passwd",
            "http://[::1]/",
            "http://192.168.1.1/",
            "https://u:p@a.com/",
            "http://nas/",
        ] {
            assert!(check_url(u).is_err(), "{u}");
        }
        for u in [
            "https://youtu.be/x",
            "https://music.youtube.com/watch?v=x",
            "https://www.bilibili.com/video/BV1",
            "https://b23.tv/x",
        ] {
            assert!(known_site(u), "{u}");
        }
        for u in [
            "https://notyoutube.com/x",
            "https://youtube.com.evil.example/",
            "https://evil.example/?youtube.com",
            "https://vimeo.com/1",
            "https://youtube.com@evil.example/",
        ] {
            assert!(!known_site(u), "{u}");
        }
    }
    #[tokio::test]
    async fn local_paths() {
        let d = std::env::temp_dir().join(format!("kara-server-{}", new_id()));
        std::fs::create_dir_all(d.join("dir.mp3")).unwrap();
        std::fs::write(d.join("a.mp3"), "x").unwrap();
        std::fs::write(d.join("a.txt"), "x").unwrap();
        let at = |n: &str| d.join(n).to_string_lossy().into_owned();
        let ok = local_file(&at("a.mp3")).await.unwrap();
        assert!(ok.is_file() && !ok.to_string_lossy().starts_with(r"\\?\"));
        for p in [
            at("a.txt"),
            at("dir.mp3"),
            at("none.mp3"),
            "a.mp3".into(),
            r"\\.\PhysicalDrive0".into(),
            r"\\?\C:\a.mp3".into(),
            "a\0.mp3".into(),
        ] {
            assert!(local_file(&p).await.is_err(), "{p}");
        }
        let _ = std::fs::remove_dir_all(d);
    }
}
