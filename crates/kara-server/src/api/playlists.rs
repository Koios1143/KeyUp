use super::Body;
use crate::{
    error::{ApiResult, AppError},
    playlists as db,
    security::Auth,
    services::active,
    state::AppState,
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use kara_core::*;
use rusqlite::params;
use std::collections::HashMap;

#[derive(Clone, Copy)]
enum Need {
    View,
    Edit,
    Manage,
}
/// Gets a playlist and checks permissions. A playlist one cannot see always returns 404, without
/// revealing that it exists.
async fn open(app: &AppState, auth: &Auth, id: &str, need: Need) -> ApiResult<Playlist> {
    auth.reader()?;
    let id = id.to_string();
    let l = app.db.read(move |c| db::get_head(c, &id)).await?;
    let me = auth.profile.as_ref();
    if !db::can_view(&l, me) {
        return Err(AppError::not_found("playlist"));
    }
    if match need {
        Need::View => true,
        Need::Edit => db::can_edit(&l, me),
        Need::Manage => db::can_manage(&l, me),
    } {
        Ok(l)
    } else {
        Err(AppError::forbidden("not your playlist"))
    }
}
/// Confirms at import time that songs can be added to this playlist.
pub async fn check_edit(app: &AppState, auth: &Auth, id: &str) -> ApiResult<()> {
    open(app, auth, id, Need::Edit).await.map(|_| ())
}
/// The full content. Replaces the old state in the database with the live progress of jobs.
async fn full(app: &AppState, id: &str) -> ApiResult<Json<Playlist>> {
    let id = id.to_string();
    let mut l = app.db.read(move |c| db::get(c, &id)).await?;
    if l.items.iter().any(|i| i.job.is_some()) {
        let jobs: HashMap<Id, ImportJob> =
            app.services.imports.jobs().await.into_iter().map(|j| (j.id.clone(), j)).collect();
        for i in &mut l.items {
            if let Some(j) = &mut i.job
                && let Some(n) = jobs.get(&j.id)
            {
                *j = n.clone();
            }
            // No longer attach the job once the song can be sung and the job has ended.
            if i.song.is_some()
                && i.job.as_ref().is_some_and(|j| !active(j) && j.state != JobState::Failed)
            {
                i.job = None;
            }
        }
    }
    Ok(Json(l))
}
/// Notifies other devices and returns the updated content.
async fn changed(app: &AppState, id: &str) -> ApiResult<Json<Playlist>> {
    app.playlist_changed(id);
    full(app, id).await
}

pub async fn list(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Vec<Playlist>>> {
    auth.reader()?;
    let me = auth.id().map(str::to_string);
    Ok(Json(app.db.read(move |c| db::list(c, me.as_deref())).await?))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct New {
    name: String,
    #[serde(default)]
    shared: bool,
    #[serde(default)]
    collaborative: bool,
}
pub async fn create(
    State(app): State<AppState>,
    auth: Auth,
    Body(b): Body<New>,
) -> ApiResult<(StatusCode, Json<Playlist>)> {
    let me = auth.member()?.id.clone();
    let id = app.db.write(move |c| db::create(c, &me, &b.name, b.shared, b.collaborative)).await?;
    Ok((StatusCode::CREATED, changed(&app, &id).await?))
}
pub async fn get(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Playlist>> {
    open(&app, &auth, &id, Need::View).await?;
    full(&app, &id).await
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    name: Option<String>,
    shared: Option<bool>,
    collaborative: Option<bool>,
}
pub async fn patch(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Body(b): Body<Edit>,
) -> ApiResult<Json<Playlist>> {
    let l = open(&app, &auth, &id, Need::Manage).await?;
    let name = b.name.as_deref().map(db::name_ok).transpose()?.unwrap_or(l.name);
    // Collaborative editing requires sharing first; unsharing also turns collaboration off.
    let collaborative = b.collaborative.unwrap_or(l.collaborative) && b.shared != Some(false);
    let shared = b.shared.unwrap_or(l.shared) || collaborative;
    let pid = id.clone();
    app.db
        .write(move |c| {
            c.execute(
                "UPDATE playlists SET name=?2,shared=?3,collaborative=?4 WHERE id=?1",
                params![pid, name, shared, collaborative],
            )?;
            db::touch(c, &pid)
        })
        .await?;
    changed(&app, &id).await
}
pub async fn delete(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    open(&app, &auth, &id, Need::Manage).await?;
    let pid = id.clone();
    app.db.write(move |c| Ok(c.execute("DELETE FROM playlists WHERE id=?1", [pid])?)).await?;
    app.playlist_changed(&id);
    Ok(StatusCode::NO_CONTENT)
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewItem {
    song_id: Id,
    key: Option<i32>,
}
pub async fn add(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Body(b): Body<NewItem>,
) -> ApiResult<(StatusCode, Json<Playlist>)> {
    open(&app, &auth, &id, Need::Edit).await?;
    let (me, pid, song) = (auth.login()?.id.clone(), id.clone(), b.song_id.clone());
    // Songs put in a playlist stay in the library.
    if super::songs::song(&app, &song).await?.temporary {
        super::imports::can_keep(&app, &auth)?;
    }
    app.db.write(move |c| db::add_song(c, &pid, &b.song_id, b.key, &me)).await?;
    super::songs::keep(&app, &song).await?;
    Ok((StatusCode::CREATED, changed(&app, &id).await?))
}
#[derive(serde::Deserialize)]
pub struct Order {
    order: Vec<Id>,
}
pub async fn reorder(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Body(b): Body<Order>,
) -> ApiResult<Json<Playlist>> {
    open(&app, &auth, &id, Need::Edit).await?;
    let pid = id.clone();
    app.db.write(move |c| db::reorder(c, &pid, &b.order)).await?;
    changed(&app, &id).await
}
/// `null` means using the automatically suggested Key.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemEdit {
    key: Option<i32>,
}
pub async fn patch_item(
    State(app): State<AppState>,
    auth: Auth,
    Path((id, item)): Path<(String, String)>,
    Body(b): Body<ItemEdit>,
) -> ApiResult<Json<Playlist>> {
    open(&app, &auth, &id, Need::Edit).await?;
    let pid = id.clone();
    let n = app
        .db
        .write(move |c| {
            let n = c.execute(
                "UPDATE playlist_items SET key=?3 WHERE playlist_id=?1 AND id=?2",
                params![pid, item, b.key.map(|k| k.clamp(-12, 12))],
            )?;
            db::touch(c, &pid)?;
            Ok(n)
        })
        .await?;
    if n == 0 {
        return Err(AppError::not_found("playlist item"));
    }
    changed(&app, &id).await
}
pub async fn remove_item(
    State(app): State<AppState>,
    auth: Auth,
    Path((id, item)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    open(&app, &auth, &id, Need::Edit).await?;
    let pid = id.clone();
    let n = app
        .db
        .write(move |c| {
            let n = c.execute(
                "DELETE FROM playlist_items WHERE playlist_id=?1 AND id=?2",
                [&pid, &item],
            )?;
            db::touch(c, &pid)?;
            Ok(n)
        })
        .await?;
    if n == 0 {
        return Err(AppError::not_found("playlist item"));
    }
    app.playlist_changed(&id);
    Ok(StatusCode::NO_CONTENT)
}
