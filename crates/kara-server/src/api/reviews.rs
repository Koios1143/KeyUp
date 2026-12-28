//! Checking new songs before they join the library, see "Confirming imports" in docs/CONTRACTS.md.
//! The content to check includes the first lines of the lyrics and is not written to the log.
use super::{
    Body,
    imports::{can_import, find},
};
use crate::{
    error::{ApiResult, AppError},
    library,
    security::Auth,
    services::active,
    state::{App, AppState},
    util::{clean_text, is_id},
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use kara_core::*;

const MAX_BATCH: usize = 200;

/// Guests can only see the songs they imported.
pub fn sees(me: Option<&Profile>, j: &ImportJob) -> bool {
    me.is_some_and(|p| {
        (p.role != Role::Guest && !p.pending) || j.requested_by.as_ref() == Some(&p.id)
    })
}
pub fn hide(me: Option<&Profile>, j: &mut ImportJob) {
    if !sees(me, j) {
        (j.review, j.asks_name) = (None, None);
    }
}
fn own(me: &Profile, j: &ImportJob) -> bool {
    me.role == Role::Owner || j.requested_by.as_ref() == Some(&me.id)
}
/// Only the person who imported it and the owner can check it.
async fn mine(app: &App, auth: &Auth, id: &str) -> ApiResult<ImportJob> {
    let me = auth.login()?;
    let j = find(app, id).await?;
    if !own(me, &j) {
        return Err(AppError::forbidden("not your import"));
    }
    unsettled(app, me, &j).await?;
    Ok(j)
}
/// Guests can only answer for songs not yet in the library, or ones they brought that are still
/// asking them. Importing a link the library already has also yields a job, which must not allow
/// changing someone else's song; that is the members' `/songs/{id}/fix`.
pub(super) async fn unsettled(app: &App, me: &Profile, j: &ImportJob) -> ApiResult<()> {
    let asked = j.review.is_some() || j.needs_info.is_some() || j.asks_name.is_some();
    settled(app, me, j, move |mine| asked && mine).await
}
/// Redoing a finished job reprocesses that song, which guests can only do to songs they brought.
/// Failed ones are not restricted.
pub(super) async fn again(app: &App, me: &Profile, j: &ImportJob) -> ApiResult<()> {
    if j.state != JobState::Done {
        return Ok(());
    }
    settled(app, me, j, |mine| mine).await
}
/// When a guest's job points to a song in the library, `ok(whether they brought it)` decides.
async fn settled(
    app: &App,
    me: &Profile,
    j: &ImportJob,
    ok: impl Fn(bool) -> bool,
) -> ApiResult<()> {
    if me.role != Role::Guest {
        return Ok(());
    }
    let Some(id) = j.song_id.clone() else { return Ok(()) };
    match app.db.read(move |c| library::get(c, &id)).await? {
        Some(s) if s.confirmed && !ok(s.added_by.as_ref() == Some(&me.id)) => {
            Err(AppError::forbidden("the song is in the library already"))
        }
        _ => Ok(()),
    }
}
fn tidy(mut c: ConfirmRequest) -> ApiResult<ConfirmRequest> {
    c.title = c.title.map(|t| clean_text(&t, 300));
    if c.title.as_deref() == Some("") {
        return Err(AppError::invalid("title is required"));
    }
    c.artist = c.artist.map(|t| clean_text(&t, 300));
    c.lyrics = c.lyrics.filter(|l| !l.trim().is_empty());
    library::check_lyrics(c.lyrics.as_deref().unwrap_or(""))?;
    if c.lyrics.is_some() && c.candidate.is_some() {
        return Err(AppError::invalid("choose either lyrics or a candidate"));
    }
    if c.candidate.as_ref().is_some_and(|c| c.external_id.len() > 200) {
        return Err(AppError::invalid("unknown lyrics"));
    }
    Ok(c)
}
pub(super) async fn apply(app: &App, id: &str, c: ConfirmRequest) -> ApiResult<ImportJob> {
    Ok(app.services.imports.confirm(id, tidy(c)?).await?)
}

pub async fn confirm(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Body(c): Body<ConfirmRequest>,
) -> ApiResult<(StatusCode, Json<ImportJob>)> {
    mine(&app, &auth, &id).await?;
    super::imports::limit(&app, auth.login()?, "answer", 60)?;
    Ok((StatusCode::ACCEPTED, Json(apply(&app, &id, c).await?)))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Many {
    ids: Vec<Id>,
}
pub async fn confirm_many(
    State(app): State<AppState>,
    auth: Auth,
    Body(b): Body<Many>,
) -> ApiResult<Json<Vec<ConfirmResult>>> {
    auth.login()?;
    if b.ids.is_empty() || b.ids.len() > MAX_BATCH {
        return Err(AppError::invalid(format!("choose 1-{MAX_BATCH} songs")));
    }
    let mut out = vec![];
    for id in b.ids {
        let r = async {
            if !is_id(&id) {
                return Err(AppError::not_found("import"));
            }
            mine(&app, &auth, &id).await?;
            super::imports::limit(&app, auth.login()?, "answer", 60)?;
            apply(&app, &id, ConfirmRequest::default()).await
        }
        .await;
        out.push(match r {
            Ok(j) => ConfirmResult { id, job: Some(j), error: None },
            Err(e) => ConfirmResult { id, job: None, error: Some(e.0) },
        });
    }
    Ok(Json(out))
}
pub(super) async fn look_up(app: &App, id: &str, s: LyricSearch) -> ApiResult<LyricSearchResult> {
    let clean = |v: Option<String>| v.map(|v| clean_text(&v, 200)).filter(|v| !v.is_empty());
    Ok(app
        .services
        .imports
        .search_lyrics(
            id,
            LyricSearch { query: clean(s.query), title: clean(s.title), artist: clean(s.artist) },
        )
        .await?)
}
pub async fn search(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Body(s): Body<LyricSearch>,
) -> ApiResult<Json<LyricSearchResult>> {
    let me = can_import(&app, &auth)?;
    mine(&app, &auth, &id).await?;
    // Every time asks all lyrics sources.
    app.limiter.check(&format!("lyrics:{}", me.id), 30, 60.0)?;
    Ok(Json(look_up(&app, &id, s).await?))
}

// ---- Songs in the library: wrong lyrics ----

/// Same as editing charts: members and the owner. Guests can change one-time songs they requested;
/// for library songs they can only report.
async fn editable(app: &AppState, auth: &Auth, id: &str) -> ApiResult<Id> {
    let me = auth.login()?;
    let s = super::songs::song(app, id).await?;
    if me.role == Role::Guest
        && s.temporary
        && (s.added_by.as_ref() == Some(&me.id)
            || app.rooms.all().iter().any(|r| r.lock().requested(id, &me.id)))
    {
        return Ok(me.id.clone());
    }
    Ok(auth.member()?.id.clone())
}
pub async fn song_review(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<SongFix>> {
    editable(&app, &auth, &id).await?;
    Ok(Json(app.services.imports.review_song(&id).await?))
}
pub async fn song_search(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Body(s): Body<LyricSearch>,
) -> ApiResult<Json<LyricSearchResult>> {
    let me = editable(&app, &auth, &id).await?;
    app.limiter.check(&format!("lyrics:{me}"), 30, 60.0)?;
    Ok(Json(look_up(&app, &id, s).await?))
}
/// Returns 202 with a job when reprocessing is needed, and 200 when it is not.
async fn fixed(app: &AppState, r: FixResult) -> ApiResult<(StatusCode, Json<FixResult>)> {
    super::songs::refresh(app, &r.song.id).await?;
    Ok((if r.job.is_some() { StatusCode::ACCEPTED } else { StatusCode::OK }, Json(r)))
}
pub async fn fix(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Body(c): Body<ConfirmRequest>,
) -> ApiResult<(StatusCode, Json<FixResult>)> {
    let me = editable(&app, &auth, &id).await?;
    let mut c = tidy(c)?;
    // A relay's line split follows the lyrics; with new lyrics it no longer matches, so swap after
    // the song ends.
    c.now &= !app.rooms.all().iter().any(|r| r.lock().relays(&id));
    let _one = app.chart_lock.lock().await;
    let r = app.services.imports.fix_song(&id, c, Some(me)).await?;
    fixed(&app, r).await
}
pub async fn undo(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    body: Option<Json<UndoRequest>>,
) -> ApiResult<(StatusCode, Json<FixResult>)> {
    editable(&app, &auth, &id).await?;
    let _one = app.chart_lock.lock().await;
    let r = app.services.imports.undo_fix(&id, body.is_some_and(|b| b.discard_edits)).await?;
    fixed(&app, r).await
}
/// People who cannot edit (guests) report wrong lyrics, and the song appears under "Needs
/// checking".
pub async fn report(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let me = auth.login()?;
    app.limiter.check(&format!("report:{}", me.id), 20, 600.0)?;
    super::songs::song(&app, &id).await?;
    super::songs::edit_song(&app, &id, |s| s.quality.needs_review = true).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Whether the song is deleted too when this job is cancelled: only new songs not yet checked are
/// deleted, and not ones someone else is about to sing.
pub(super) async fn discard(app: &App, auth: &Auth, j: &ImportJob) -> ApiResult<bool> {
    let Some(id) = j.song_id.clone() else { return Ok(false) };
    let i = id.clone();
    if app.db.read(move |c| library::get(c, &i)).await?.is_none_or(|s| s.confirmed || s.temporary) {
        return Ok(false);
    }
    let used = app.rooms.all().iter().any(|r| r.lock().uses(&id));
    match (active(j), own(auth.login()?, j)) {
        (true, mine) => Ok(mine && !used),
        (false, false) => Err(AppError::forbidden("not your import")),
        (false, true) if used => Err(AppError::conflict("the song is in the queue of a room")),
        _ => Ok(true),
    }
}
