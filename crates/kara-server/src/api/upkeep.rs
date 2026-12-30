//! Maintenance functions of the settings page: tools, storage, rescanning the library, API
//! credentials.
use super::{Body, Q};
use crate::{
    cookies::{self, Cookies},
    db::{enum_parse, enum_str},
    error::{ApiResult, AppError},
    model_folder::Places,
    profiles::{API_PREFIX, Scope},
    security::Auth,
    services::ToolInfo,
    state::AppState,
    util::{clean_text, hex, new_id, now_ms, random_bytes, sha256_hex},
};
use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
};
use kara_core::*;
use rusqlite::{OptionalExtension, params};
use std::path::Path as FsPath;

#[derive(serde::Deserialize)]
pub struct Check {
    #[serde(default)]
    check: bool,
}
pub async fn tools(
    State(app): State<AppState>,
    auth: Auth,
    Q(q): Q<Check>,
) -> ApiResult<Json<Vec<ToolInfo>>> {
    let me = auth.owner()?;
    if q.check {
        app.limiter.check(&format!("tools:{}", me.id), 10, 600.0)?;
    }
    Ok(Json(app.services.models.tools(q.check).await?))
}
pub async fn update_tool(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<(StatusCode, Json<Vec<ToolInfo>>)> {
    auth.owner()?;
    app.services.models.update_tool(&id).await?;
    Ok((StatusCode::ACCEPTED, Json(app.services.models.tools(false).await?)))
}
pub async fn rollback_tool(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<ToolInfo>>> {
    auth.owner()?;
    app.services.models.rollback_tool(&id).await?;
    Ok(Json(app.services.models.tools(false).await?))
}

pub async fn cookies(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Vec<Cookies>>> {
    auth.owner()?;
    Ok(Json(cookies::list(&app.cfg.data_dir)))
}
pub async fn put_cookies(
    State(app): State<AppState>,
    auth: Auth,
    Path(site): Path<String>,
    body: Bytes,
) -> ApiResult<Json<Vec<Cookies>>> {
    auth.owner()?;
    cookies::save(&app.cfg.data_dir, &site, &body)?;
    Ok(Json(cookies::list(&app.cfg.data_dir)))
}
pub async fn delete_cookies(
    State(app): State<AppState>,
    auth: Auth,
    Path(site): Path<String>,
) -> ApiResult<Json<Vec<Cookies>>> {
    auth.owner()?;
    cookies::remove(&app.cfg.data_dir, &site)?;
    Ok(Json(cookies::list(&app.cfg.data_dir)))
}

#[derive(serde::Serialize)]
pub struct Scanned {
    songs: usize,
}
/// Rereads the library folder, including song packages the user added or deleted by hand.
pub async fn rescan(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Scanned>> {
    let me = auth.owner()?;
    app.limiter.check(&format!("rescan:{}", me.id), 6, 60.0)?;
    app.services.imports.rescan().await?;
    let songs = app.scan_library(false).await?;
    app.sync_rooms();
    Ok(Json(Scanned { songs }))
}

#[derive(serde::Serialize)]
pub struct Usage {
    id: &'static str,
    bytes: f64,
}
#[derive(serde::Serialize)]
pub struct Storage {
    categories: Vec<Usage>,
    total: f64,
    /** Free space on the disk holding the library. */
    library_free: Option<f64>,
    /** Free space on the disk holding the data folder. */
    data_free: Option<f64>,
}
/// Does not follow links; unreadable entries are skipped.
fn size(p: &FsPath) -> u64 {
    let Ok(m) = std::fs::symlink_metadata(p) else { return 0 };
    if !m.is_dir() {
        return if m.is_file() { m.len() } else { 0 };
    }
    std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| size(&e.path())).sum()
}
pub async fn storage(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Storage>> {
    auth.owner()?;
    let (data, lib) = (app.cfg.data_dir.clone(), app.library());
    let Places { models, runtime, .. } = Places::of(&app.cfg);
    let s = tokio::task::spawn_blocking(move || {
        let (mut video, mut audio, mut original, mut other) = (0, 0, 0, 0);
        for f in std::fs::read_dir(&lib)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .flat_map(|d| std::fs::read_dir(d.path()).into_iter().flatten().flatten())
        {
            let (p, name) = (f.path(), f.file_name().to_string_lossy().to_lowercase());
            *match name.rsplit('.').next().unwrap_or_default() {
                _ if name.starts_with("original.") => &mut original,
                "mp4" | "webm" | "mkv" => &mut video,
                "flac" => &mut audio,
                _ => &mut other,
            } += size(&p);
        }
        let d = |n: &str| size(&data.join(n));
        let db = ["karaoke.db", "karaoke.db-wal", "karaoke.db-shm"].iter().map(|n| d(n)).sum();
        let uv = if runtime == data { 0 } else { size(&runtime.join("cache")) };
        let v = [
            ("video", video),
            ("stems", audio),
            ("original", original),
            ("song_data", other),
            ("models", size(&models)),
            ("worker", size(&runtime.join("worker-env"))),
            ("tools", d("tools")),
            ("cache", d("cache") + d("compute") + uv),
            ("uploads", d("uploads")),
            ("recordings", d("recordings")),
            ("backgrounds", d("backgrounds")),
            ("backups", d("backups")),
            ("database", db),
        ];
        let free = |p: &FsPath| kara_ml::disk_free_bytes(p).map(|b| b as f64);
        Storage {
            total: v.iter().map(|x| x.1 as f64).sum(),
            categories: v.map(|(id, b)| Usage { id, bytes: b as f64 }).into(),
            library_free: free(&lib),
            data_free: free(&data),
        }
    })
    .await
    .map_err(AppError::internal)?;
    Ok(Json(s))
}

/// Maximum number of credentials per person.
const MAX_TOKENS: i64 = 20;
#[derive(serde::Serialize)]
pub struct ApiToken {
    id: Id,
    name: String,
    scope: Scope,
    created_at: f64,
    last_used_at: Option<f64>,
    expires_at: Option<f64>,
}
#[derive(serde::Serialize)]
pub struct Issued {
    #[serde(flatten)]
    info: ApiToken,
    /** Visible only this once. */
    token: String,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewToken {
    name: String,
    scope: Scope,
    expires_days: Option<u32>,
}
pub async fn tokens(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Vec<ApiToken>>> {
    auth.member()?;
    let me = auth.person()?.id.clone();
    Ok(Json(app.db.read(move |c| {
        let mut s = c.prepare("SELECT id,name,scope,created_at,last_used_at,expires_at FROM api_tokens WHERE profile_id=?1 ORDER BY created_at DESC")?;
        Ok(s.query_map([me], |r| Ok(ApiToken { id: r.get(0)?, name: r.get(1)?, scope: enum_parse(&r.get::<_, String>(2)?).unwrap_or(Scope::Read), created_at: r.get(3)?, last_used_at: r.get(4)?, expires_at: r.get(5)? }))?.collect::<Result<_, _>>()?)
    }).await?))
}
pub async fn create_token(
    State(app): State<AppState>,
    auth: Auth,
    Body(b): Body<NewToken>,
) -> ApiResult<(StatusCode, Json<Issued>)> {
    auth.member()?;
    let me = auth.person()?.id.clone();
    if !app.settings().features.public_api {
        return Err(AppError::disabled("public_api"));
    }
    let name = clean_text(&b.name, 60);
    if name.is_empty() || b.expires_days == Some(0) {
        return Err(AppError::invalid("name and expiry must not be empty"));
    }
    let token = format!("{API_PREFIX}{}", hex(&random_bytes::<32>()));
    let info = ApiToken {
        id: new_id(),
        name,
        scope: b.scope,
        created_at: now_ms(),
        last_used_at: None,
        expires_at: b.expires_days.map(|d| now_ms() + d.min(3650) as f64 * 86_400_000.0),
    };
    let (hash, r) = (
        sha256_hex(token.as_bytes()),
        (
            info.id.clone(),
            info.name.clone(),
            enum_str(&info.scope),
            info.created_at,
            info.expires_at,
        ),
    );
    app.db.write(move |c| {
        if c.query_row("SELECT COUNT(*) FROM api_tokens WHERE profile_id=?1", [&me], |r| r.get::<_, i64>(0))? >= MAX_TOKENS { return Err(AppError::conflict("too many tokens")); }
        Ok(c.execute("INSERT INTO api_tokens(id,profile_id,name,scope,token_hash,created_at,expires_at) VALUES(?1,?2,?3,?4,?5,?6,?7)", params![r.0, me, r.1, r.2, hash, r.3, r.4])?)
    }).await?;
    Ok((StatusCode::CREATED, Json(Issued { info, token })))
}
/// Invalidated immediately; WebSockets opened with it are also disconnected.
pub async fn delete_token(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let me = auth.person()?.id.clone();
    let hash: Option<String> = app
        .db
        .write(move |c| {
            Ok(c.query_row(
                "DELETE FROM api_tokens WHERE id=?1 AND profile_id=?2 RETURNING token_hash",
                [id, me],
                |r| r.get(0),
            )
            .optional()?)
        })
        .await?;
    let _ = app.revoked.send(hash.ok_or_else(|| AppError::not_found("token"))?);
    Ok(StatusCode::NO_CONTENT)
}
