use super::{Body, imports::can_import};
use crate::{
    error::{ApiResult, AppError},
    images, music_servers,
    security::Auth,
    state::AppState,
};
use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use kara_core::*;

const COVER: u32 = 480;

/// Everybody who may search sees the names; where the servers are is for the owner.
pub async fn list(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Vec<MusicServer>>> {
    let owner = can_import(&app, &auth)?.role == Role::Owner;
    Ok(Json(music_servers::list(&app, owner)))
}
pub async fn connect(
    State(app): State<AppState>,
    auth: Auth,
    Body(want): Body<ConnectMusicServer>,
) -> ApiResult<Json<MusicServer>> {
    let me = auth.owner()?;
    app.limiter.check(&format!("music:{}", me.id), 20, 60.0)?;
    Ok(Json(music_servers::connect(&app, want).await?))
}
pub async fn check(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let me = auth.owner()?;
    app.limiter.check(&format!("music:{}", me.id), 20, 60.0)?;
    music_servers::check(&app, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}
pub async fn remove(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    auth.owner()?;
    music_servers::remove(&app, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}
pub async fn plex_start(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<PlexPin>> {
    let me = auth.owner()?;
    app.limiter.check(&format!("music:{}", me.id), 20, 60.0)?;
    Ok(Json(music_servers::plex_start(&app).await?))
}
pub async fn plex_poll(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<PlexSignIn>> {
    let me = auth.owner()?;
    app.limiter.check(&format!("plex:{}", me.id), 60, 60.0)?;
    Ok(Json(music_servers::plex_poll(&app, &id).await?))
}
/// Pictures of songs on the servers, for the search and the queue. Always drawn anew, so nothing
/// but a picture can come through here.
pub async fn cover(
    State(app): State<AppState>,
    auth: Auth,
    Path((id, cover)): Path<(String, String)>,
) -> ApiResult<Response> {
    auth.reader()?;
    if !app.settings().features.online_import {
        return Err(AppError::disabled("online_import"));
    }
    let raw = app.services.search.cover(&id, &cover).await?;
    let jpeg = images::process(raw, COVER, COVER).await?;
    let head = [
        (header::CONTENT_TYPE, "image/jpeg"),
        (header::CACHE_CONTROL, "private, max-age=86400"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    Ok((head, jpeg).into_response())
}
