//! Skin list, import, modification and files. The content rules are in [`crate::skins`].
use super::{Body, uploads};
use crate::{
    error::{ApiResult, AppError},
    files,
    security::Auth,
    skins::pack::{self, Slot},
    state::{App, AppState},
    util::{clean_text, new_id, write_atomic},
};
use axum::{
    Json,
    extract::{Multipart, Path, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::TryStreamExt;
use kara_core::*;
use serde::Deserialize;

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(AppError::internal)?
}
/// Receives the `file` of the form into a temporary file.
async fn receive(
    app: &App,
    me: &Profile,
    headers: &HeaderMap,
    most: u64,
    mut form: Multipart,
) -> ApiResult<uploads::Temporary> {
    let bad = |e: axum::extract::multipart::MultipartError| AppError::invalid(e.body_text());
    let announced = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|n| *n > 0);
    if announced.is_some_and(|n| n > most + (64 << 10)) {
        return Err(uploads::too_large());
    }
    while let Some(field) = form.next_field().await.map_err(bad)? {
        if field.name() == Some("file") {
            return uploads::hold(app, me.id.clone(), me.role, most, announced, field.map_err(bad))
                .await;
        }
    }
    Err(AppError::invalid("missing form field \"file\""))
}

pub async fn list(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Skins>> {
    auth.reader()?;
    Ok(Json(app.skin_list()))
}
/// Unpacking and re-encoding takes a few seconds. It still finishes when the screen is closed.
async fn change<F: Future<Output = ApiResult<Skin>> + Send + 'static>(
    app: &AppState,
    f: F,
) -> ApiResult<Json<Skin>> {
    let a = app.clone();
    app.tasks
        .spawn(async move {
            let _one = a.skins.gate.lock().await;
            let s = f.await?;
            a.skins_changed();
            Ok(Json(s))
        })
        .await
        .map_err(AppError::internal)?
}
pub async fn import(
    State(app): State<AppState>,
    auth: Auth,
    headers: HeaderMap,
    form: Multipart,
) -> ApiResult<(StatusCode, Json<Skin>)> {
    let me = auth.owner()?;
    app.skins.room()?;
    let up = receive(&app, me, &headers, pack::MAX_BYTES, form).await?;
    let a = app.clone();
    Ok((
        StatusCode::CREATED,
        change(&app, async move {
            blocking(move || {
                let r = a.skins.import(&up.file());
                drop(up);
                r
            })
            .await
        })
        .await?,
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct New {
    name: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    theme: SkinTheme,
}
fn title(s: &str) -> ApiResult<String> {
    Some(clean_text(s, 60))
        .filter(|n| !n.is_empty())
        .ok_or_else(|| AppError::invalid("name is empty"))
}
pub async fn create(
    State(app): State<AppState>,
    auth: Auth,
    Body(b): Body<New>,
) -> ApiResult<(StatusCode, Json<Skin>)> {
    auth.owner()?;
    pack::check_theme(&b.theme)?;
    let s = Skin {
        id: new_id(),
        name: title(&b.name)?,
        author: clean_text(&b.author, 60),
        version: "1.0".into(),
        theme: b.theme,
        files: vec![],
        css: false,
        bytes: 0.0,
        rev: String::new(),
        updated_at: 0.0,
    };
    let a = app.clone();
    Ok((
        StatusCode::CREATED,
        change(&app, async move {
            blocking(move || {
                a.skins.room()?;
                a.skins.put(s)
            })
            .await
        })
        .await?,
    ))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    name: Option<String>,
    author: Option<String>,
    version: Option<String>,
    theme: Option<SkinTheme>,
    /** Empty string deletes. */
    css: Option<String>,
}
pub async fn patch(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Body(b): Body<Edit>,
) -> ApiResult<Json<Skin>> {
    auth.owner()?;
    if let Some(t) = &b.theme {
        pack::check_theme(t)?;
    }
    let name = b.name.as_deref().map(title).transpose()?;
    let a = app.clone();
    change(&app, async move {
        blocking(move || {
            let mut s = a.skins.get(&id)?;
            if let Some(n) = name {
                s.name = n;
            }
            if let Some(x) = b.author {
                s.author = clean_text(&x, 60);
            }
            if let Some(x) = b.version {
                s.version = clean_text(&x, 20);
            }
            if let Some(t) = b.theme {
                s.theme = t;
            }
            if let Some(c) = b.css {
                let to = a.skins.folder(&id).join(pack::STYLE);
                if c.trim().is_empty() {
                    if s.css {
                        std::fs::remove_file(&to)?;
                    }
                    s.css = false;
                } else {
                    pack::check_css(&c, &|p| has(&s, p))?;
                    write_atomic(&to, c.as_bytes())?;
                    s.css = true;
                }
            }
            a.skins.put(s)
        })
        .await
    })
    .await
}
fn has(s: &Skin, path: &str) -> bool {
    let k = pack::stem(path);
    s.files.iter().any(|f| pack::stem(&f.path) == k)
}

/// Location of a file: fixed folders and file names; the extension does not matter.
fn place(folder: &str, name: &str) -> ApiResult<(String, Slot)> {
    let p = format!("{folder}/{name}");
    pack::slot(&p)
        .map(|s| (pack::stem(&p), s))
        .ok_or_else(|| AppError::invalid("unknown place in a skin"))
}
pub async fn put_file(
    State(app): State<AppState>,
    auth: Auth,
    Path((id, folder, name)): Path<(String, String, String)>,
    headers: HeaderMap,
    form: Multipart,
) -> ApiResult<Json<Skin>> {
    let me = auth.owner()?;
    let (path, slot) = place(&folder, &name)?;
    app.skins.get(&id)?;
    let up = receive(&app, me, &headers, slot.limit(), form).await?;
    let a = app.clone();
    change(&app, async move {
        blocking(move || {
            let bytes = std::fs::read(up.file())?;
            drop(up);
            let (f, bytes) = pack::accept(&path, bytes)?;
            let mut s = a.skins.get(&id)?;
            let old =
                s.files.iter().position(|x| pack::stem(&x.path) == path).map(|i| s.files.remove(i));
            if s.files.len() >= pack::MAX_FILES {
                return Err(AppError::new(ErrorCode::SkinLimit, "too many files"));
            }
            if s.files.iter().map(|x| x.bytes).sum::<f64>() + f.bytes > pack::MAX_BYTES as f64 {
                return Err(AppError::new(ErrorCode::SkinLimit, "the skin is too large"));
            }
            let dir = a.skins.folder(&id);
            write_atomic(&dir.join(&f.path), &bytes)?;
            if let Some(o) = old.filter(|o| o.path != f.path) {
                let _ = std::fs::remove_file(dir.join(o.path));
            }
            s.files.push(f);
            s.files.sort_by(|a, b| a.path.cmp(&b.path));
            a.skins.put(s)
        })
        .await
    })
    .await
}
pub async fn delete_file(
    State(app): State<AppState>,
    auth: Auth,
    Path((id, folder, name)): Path<(String, String, String)>,
) -> ApiResult<Json<Skin>> {
    auth.owner()?;
    let (path, _) = place(&folder, &name)?;
    let a = app.clone();
    change(&app, async move {
        blocking(move || {
            let mut s = a.skins.get(&id)?;
            let i = s
                .files
                .iter()
                .position(|x| pack::stem(&x.path) == path)
                .ok_or_else(|| AppError::not_found("file"))?;
            let gone = a.skins.folder(&id).join(s.files.remove(i).path);
            let s = a.skins.put(s)?;
            let _ = std::fs::remove_file(gone);
            Ok(s)
        })
        .await
    })
    .await
}
pub async fn remove(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    auth.owner()?;
    let _one = app.skins.gate.lock().await;
    let gone = app.skins.remove(&id)?;
    // If the host is using it, switch back to the built-in appearance; accounts that chose it keep
    // the id, and screens that cannot find it use the built-in one.
    let used = {
        let _g = app.settings_lock.lock().await;
        let mut s = (*app.settings()).clone();
        if s.skin.id.as_ref() == Some(&id) {
            s.skin = SkinChoice::default();
            app.apply_settings(s).await?;
            true
        } else {
            false
        }
    };
    if !used {
        app.skins_changed();
    }
    uploads::sweep(gone);
    Ok(StatusCode::NO_CONTENT)
}

const LONG: &str = "private, max-age=31536000, immutable";
fn mime(path: &str) -> Option<&'static str> {
    Some(match path.rsplit_once('.')?.1 {
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "flac" => "audio/flac",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "txt" => "text/plain; charset=utf-8",
        _ => return None,
    })
}
/// A skin file. `rev` only changes the URL, so the browser reloads when the content changes;
/// relative URLs in `style.css` also fall under the same `rev`.
pub async fn file(
    State(app): State<AppState>,
    auth: Auth,
    Path((id, _rev, path)): Path<(String, String, String)>,
    method: Method,
    headers: HeaderMap,
) -> ApiResult<Response> {
    auth.reader()?;
    let s = app.skins.get(&id)?;
    let mut r = if path == pack::STYLE {
        if !s.css {
            return Err(AppError::not_found("file"));
        }
        let (from, css) = (app.skins.folder(&id).join(pack::STYLE), s.clone());
        // Checked again every time, so improvements to the checks also apply to previously imported
        // skins.
        let out = blocking(move || {
            let t = std::fs::read_to_string(from)?;
            pack::check_css(&t, &|p| has(&css, p) || pack::slot(p).is_some_and(Slot::in_css))
        })
        .await?;
        ([(header::CONTENT_TYPE, "text/css; charset=utf-8"), (header::CACHE_CONTROL, LONG)], out)
            .into_response()
    } else {
        let k = pack::stem(&path);
        let f = s
            .files
            .iter()
            .find(|f| pack::stem(&f.path) == k)
            .ok_or_else(|| AppError::not_found("file"))?;
        files::serve(
            &app.skins.folder(&id).join(&f.path),
            &method,
            &headers,
            mime(&f.path).ok_or_else(|| AppError::not_found("file"))?,
            LONG,
        )
        .await?
    };
    // Even when the URL is opened directly, it must not load anything or run scripts.
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    h.insert("cross-origin-resource-policy", HeaderValue::from_static("same-origin"));
    Ok(r)
}
/// The `style.css` written by the author, used when editing.
pub async fn css(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    auth.owner()?;
    let s = app.skins.get(&id)?;
    let text = if s.css {
        tokio::fs::read_to_string(app.skins.folder(&id).join(pack::STYLE)).await?
    } else {
        String::new()
    };
    Ok(Json(serde_json::json!({ "css": text })))
}
/// Only one packing at a time, because the whole file is held in memory.
static PACKING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
pub async fn export(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    auth.reader()?;
    let s = app.skins.get(&id)?;
    let _one = PACKING.acquire().await.map_err(AppError::internal)?;
    let dir = app.skins.folder(&id);
    let name = s.name.clone();
    let b = blocking(move || pack::pack(&s, &dir)).await?;
    let safe: String =
        name.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let file = format!(
        "attachment; filename=\"skin.kuskin\"; filename*=UTF-8''{}",
        percent_encoding::utf8_percent_encode(
            &format!("{safe}.kuskin"),
            percent_encoding::NON_ALPHANUMERIC
        )
    );
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip".to_string()),
            (header::CONTENT_DISPOSITION, file),
        ],
        b,
    )
        .into_response())
}
