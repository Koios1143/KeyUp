use super::Body;
use crate::{
    error::{ApiResult, AppError},
    rooms::{RoomCell, room_name},
    security::Auth,
    state::AppState,
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use kara_core::*;
use std::sync::Arc;

#[derive(serde::Deserialize)]
pub struct NewRoom {
    name: String,
    #[serde(default)]
    mode: RoomMode,
}

pub async fn create(
    State(app): State<AppState>,
    auth: Auth,
    Body(b): Body<NewRoom>,
) -> ApiResult<(StatusCode, Json<Room>)> {
    if !app.settings().features.online_rooms {
        return Err(AppError::disabled("online_rooms"));
    }
    let me = auth.member()?;
    let r = app.rooms.create(&room_name(&b.name)?, b.mode, me.id.clone())?;
    app.sync_rooms();
    let room = r.lock().room.clone();
    Ok((StatusCode::CREATED, Json(room)))
}
fn find(app: &AppState, auth: &Auth, code: &str) -> ApiResult<Arc<RoomCell>> {
    auth.reader()?;
    app.enter(&auth.peer, auth.profile.as_ref(), Some(code))
}
pub async fn get(
    State(app): State<AppState>,
    auth: Auth,
    Path(code): Path<String>,
) -> ApiResult<Json<Room>> {
    let r = find(&app, &auth, &code)?.lock().full();
    Ok(Json(r))
}
pub async fn list(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Vec<Room>>> {
    if !auth.peer.local {
        auth.member()?;
    }
    let mut v: Vec<Room> = app.rooms.all().iter().map(|r| r.lock().room.clone()).collect();
    v.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(Json(v))
}
pub async fn delete(
    State(app): State<AppState>,
    auth: Auth,
    Path(code): Path<String>,
) -> ApiResult<StatusCode> {
    let me = auth.login()?;
    let r = find(&app, &auth, &code)?;
    if r.is_local {
        return Err(AppError::forbidden("the local room cannot be deleted"));
    }
    if me.role != Role::Owner && r.lock().creator.as_ref() != Some(&me.id) {
        return Err(AppError::forbidden("not your room"));
    }
    app.close_room(&r).await?;
    Ok(StatusCode::NO_CONTENT)
}
/// 換掉本機房間的房號，例如房號被不該知道的人看到時。裡面的人不受影響。
pub async fn renew_code(
    State(app): State<AppState>,
    auth: Auth,
    Path(code): Path<String>,
) -> ApiResult<Json<Room>> {
    if !auth.peer.local {
        auth.member()?;
    }
    let r = find(&app, &auth, &code)?;
    if !r.is_local {
        return Err(AppError::forbidden("only the room of this host can get a new code"));
    }
    app.renew_code(&r).await?;
    let v = r.lock().full();
    Ok(Json(v))
}
/// 目前歌曲會錄音的歌手。舞台收音前先問，沒列出的人不錄。
pub async fn recorded(
    State(app): State<AppState>,
    auth: Auth,
    Path(code): Path<String>,
) -> ApiResult<Json<Vec<Id>>> {
    let r = find(&app, &auth, &code)?;
    if !app.settings().features.recording {
        return Ok(Json(vec![]));
    }
    let mut v: Vec<Id> = r
        .lock()
        .room
        .current
        .iter()
        .flat_map(|c| c.recorded())
        .filter_map(|s| s.profile.as_ref().map(|p| p.id.clone()))
        .collect();
    v.sort();
    Ok(Json(v))
}
/// 不必加入就能讓主機的房間暫停：人在別的房間時，主機可能還在播歌。
pub async fn pause(
    State(app): State<AppState>,
    auth: Auth,
    Path(code): Path<String>,
) -> ApiResult<StatusCode> {
    let r = find(&app, &auth, &code)?;
    if !r.is_local {
        return Err(AppError::forbidden("only the room of this host can be paused from outside"));
    }
    app.with_room(&r, |r, ctx, _| r.pause_from_away(auth.profile.as_ref(), auth.peer.local, ctx))?;
    Ok(StatusCode::NO_CONTENT)
}
#[derive(serde::Serialize)]
pub struct ChainItem {
    member_id: Id,
    order: u8,
    delay_ms: f64,
}
/// Chain 模式中每個人的伴奏要比伺服器時鐘晚多少播放。
pub async fn chain(
    State(app): State<AppState>,
    auth: Auth,
    Path(code): Path<String>,
) -> ApiResult<Json<Vec<ChainItem>>> {
    let v = find(&app, &auth, &code)?.lock().chain();
    Ok(Json(
        v.into_iter()
            .map(|(member_id, order, delay_ms)| ChainItem { member_id, order, delay_ms })
            .collect(),
    ))
}
