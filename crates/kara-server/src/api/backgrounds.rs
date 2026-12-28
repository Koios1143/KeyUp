//! Rotating background: when a song has no picture, the stage plays images and videos prepared by
//! the owner.
//!
//! The files and the list are both in `backgrounds/`. The list is `list.json`, in playback order.
use super::{Body, uploads};
use crate::{
    containers::{self, Kind},
    error::{ApiResult, AppError},
    files, images,
    security::Auth,
    state::{App, AppState},
    util::{clean_text, new_id, write_atomic},
};
use axum::{
    Json,
    extract::{Multipart, Path, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::Response,
};
use futures_util::TryStreamExt;
use kara_core::*;
use std::{
    path::{Path as FsPath, PathBuf},
    sync::Mutex,
};

pub const MAX_FILE: u64 = 500 << 20;
pub const MAX_ITEMS: usize = 200;
/// Upper limit of the long side of an image.
const MAX_SIDE: u32 = 3840;
const LIST: &str = "list.json";
/// An unreadable list is renamed to this; while it exists, files are not cleaned up.
const BAD: &str = "list.bad.json";

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Stored {
    file: String,
    #[serde(flatten)]
    item: BackgroundItem,
}
pub struct Store {
    dir: PathBuf,
    items: Mutex<Vec<Stored>>,
}
impl Store {
    /// Removes list entries that have no file, and files that are not in the list (left over from
    /// an interrupted run).
    pub fn open(data: &FsPath) -> Self {
        let dir = data.join("backgrounds");
        let mut items: Vec<Stored> = match crate::library::read_json(&dir.join(LIST)) {
            Ok(l) => l.unwrap_or_default(),
            Err(e) => {
                tracing::error!("read backgrounds: {e}");
                let _ = std::fs::rename(dir.join(LIST), dir.join(BAD));
                vec![]
            }
        };
        items.retain(|s| dir.join(&s.file).is_file());
        if !dir.join(BAD).exists() {
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if n != LIST && !items.iter().any(|s| s.file == n) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        Self { dir, items: Mutex::new(items) }
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Stored>> {
        self.items.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn list(&self) -> Vec<BackgroundItem> {
        self.lock().iter().map(|s| s.item.clone()).collect()
    }
    /// Saves after changing; the list stays unchanged if saving fails.
    fn edit<T>(&self, f: impl FnOnce(&mut Vec<Stored>) -> ApiResult<T>) -> ApiResult<T> {
        let mut g = self.lock();
        let mut new = g.clone();
        let out = f(&mut new)?;
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(&self.dir.join(LIST), &serde_json::to_vec_pretty(&new)?)?;
        *g = new;
        Ok(out)
    }
}
impl App {
    pub fn backgrounds(&self) -> Backgrounds {
        Backgrounds {
            settings: self.settings().backgrounds.clone(),
            items: self.background_files.list(),
        }
    }
    pub fn backgrounds_changed(&self) {
        self.rooms.broadcast(
            &ServerMessage::BackgroundsChanged { backgrounds: self.backgrounds() },
            false,
        );
    }
}
fn limit() -> AppError {
    AppError::new(ErrorCode::BackgroundLimit, "at most 200 background files")
}
fn unsupported() -> AppError {
    AppError::new(
        ErrorCode::UnsupportedFormat,
        "backgrounds must be JPEG, PNG or WebP pictures, or MP4, MOV, WebM or MKV videos",
    )
}

pub async fn list(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Backgrounds>> {
    auth.reader()?;
    Ok(Json(app.backgrounds()))
}
pub async fn file(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    method: Method,
    headers: HeaderMap,
) -> ApiResult<Response> {
    auth.reader()?;
    let name = app
        .background_files
        .lock()
        .iter()
        .find(|s| s.item.id == id)
        .map(|s| s.file.clone())
        .ok_or_else(|| AppError::not_found("background"))?;
    let mime = files::media_mime(&name).ok_or_else(|| AppError::not_found("background"))?;
    files::serve(
        &app.background_files.dir.join(&name),
        &method,
        &headers,
        mime,
        "private, max-age=31536000, immutable",
    )
    .await
}

pub async fn add(
    State(app): State<AppState>,
    auth: Auth,
    headers: HeaderMap,
    mut form: Multipart,
) -> ApiResult<(StatusCode, Json<BackgroundItem>)> {
    let me = auth.owner()?;
    if app.background_files.lock().len() >= MAX_ITEMS {
        return Err(limit());
    }
    let bad = |e: axum::extract::multipart::MultipartError| AppError::invalid(e.body_text());
    // Length of the whole request, a few hundred bytes more than the file.
    let announced = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|n| *n > 0);
    if announced.is_some_and(|n| n > MAX_FILE + (64 << 10)) {
        return Err(uploads::too_large());
    }
    while let Some(field) = form.next_field().await.map_err(bad)? {
        if field.name() != Some("file") {
            continue;
        }
        let name = clean_text(
            field.file_name().unwrap_or("").rsplit(['/', '\\']).next().unwrap_or(""),
            100,
        );
        let up =
            uploads::hold(&app, me.id.clone(), me.role, MAX_FILE, announced, field.map_err(bad))
                .await?;
        let (a, name) = (app.clone(), if name.is_empty() { "background".into() } else { name });
        // Conversion may take several minutes. It still finishes when the screen is closed or a
        // proxy gives up first, and completion is learned from a notification.
        let work = app.tasks.spawn(async move {
            let item = keep(&a, name, up.file()).await?;
            drop(up);
            a.backgrounds_changed();
            Ok::<_, AppError>(item)
        });
        return Ok((StatusCode::CREATED, Json(work.await.map_err(AppError::internal)??)));
    }
    Err(AppError::invalid("missing form field \"file\""))
}
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> ApiResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(AppError::internal)
}
/// Conversion uses a lot of memory, so only one at a time.
static CONVERT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
/// Converts to an MP4 that all browsers can play, placed next to the original. Without FFmpeg, only
/// formats browsers already support are accepted and used as they are.
async fn convert(app: &AppState, from: PathBuf, kind: Kind) -> ApiResult<(PathBuf, Kind)> {
    let to = from.with_file_name("converted");
    let r = {
        let _one = CONVERT.acquire().await.map_err(AppError::internal)?;
        uploads::Space::new(app).check(0)?;
        app.services.models.background_video(&from, &to, &app.shutdown).await
    };
    match r {
        Ok(()) => Ok((to, Kind::Mp4)),
        Err(e) if e.code == ErrorCode::ToolsMissing && matches!(kind, Kind::Mp4 | Kind::WebM) => {
            Ok((from, kind))
        }
        Err(e) => Err(e.into()),
    }
}
/// Checks the content, converts the format, then appends it to the list.
async fn keep(app: &AppState, name: String, from: PathBuf) -> ApiResult<BackgroundItem> {
    let p = from.clone();
    let kind = blocking(move || containers::sniff(&p)).await??.ok_or_else(unsupported)?;
    let (id, dir) = (new_id(), app.background_files.dir.clone());
    tokio::fs::create_dir_all(&dir).await?;
    let picture = matches!(kind, Kind::Jpeg | Kind::Png | Kind::WebP);
    let (from, kind) = if picture { (from, kind) } else { convert(app, from, kind).await? };
    let ext = match kind {
        Kind::Mp4 => "mp4",
        Kind::WebM => "webm",
        _ => "jpg",
    };
    let file = format!("{id}.{ext}");
    let to = dir.join(&file);
    let (width, height, duration_ms) = if picture {
        let (jpeg, w, h) = images::fit(from, MAX_SIDE).await?;
        let to = to.clone();
        blocking(move || write_atomic(&to, &jpeg)).await??;
        (w, h, None)
    } else {
        let p = from.clone();
        let v = blocking(move || containers::video(&p, kind))
            .await?
            .ok()
            .flatten()
            .ok_or_else(unsupported)?;
        tokio::fs::rename(&from, &to).await?;
        (v.width, v.height, v.duration_ms)
    };
    let a = app.clone();
    blocking(move || {
        let r = std::fs::metadata(&to).map_err(AppError::from).and_then(|m| {
            let item = BackgroundItem {
                url: format!("/api/v1/backgrounds/{id}/file"),
                id,
                kind: if picture { BackgroundKind::Image } else { BackgroundKind::Video },
                name,
                width,
                height,
                duration_ms,
                bytes: m.len() as f64,
            };
            a.background_files.edit(|l| {
                if l.len() >= MAX_ITEMS {
                    return Err(limit());
                }
                l.push(Stored { file, item: item.clone() });
                Ok(item)
            })
        });
        if r.is_err() {
            let _ = std::fs::remove_file(&to);
        }
        r
    })
    .await?
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Order {
    order: Vec<Id>,
}
pub async fn reorder(
    State(app): State<AppState>,
    auth: Auth,
    Body(b): Body<Order>,
) -> ApiResult<Json<Backgrounds>> {
    auth.owner()?;
    app.background_files.edit(|l| {
        let stale = || AppError::conflict("the list has changed");
        if b.order.len() != l.len() {
            return Err(stale());
        }
        let mut old = std::mem::take(l);
        for id in &b.order {
            let i = old.iter().position(|s| s.item.id == *id).ok_or_else(stale)?;
            l.push(old.swap_remove(i));
        }
        Ok(())
    })?;
    app.backgrounds_changed();
    Ok(Json(app.backgrounds()))
}
pub async fn remove(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    auth.owner()?;
    let gone = app.background_files.edit(|l| {
        let i = l
            .iter()
            .position(|s| s.item.id == id)
            .ok_or_else(|| AppError::not_found("background"))?;
        Ok(l.remove(i))
    })?;
    app.backgrounds_changed();
    // A screen may still be playing it; if it cannot be deleted, try again later.
    uploads::sweep(app.background_files.dir.join(gone.file));
    Ok(StatusCode::NO_CONTENT)
}
