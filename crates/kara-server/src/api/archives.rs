//! `.kara` 歌曲檔：匯出下載與匯入。
use super::{Body, imports::can_keep, uploads};
use crate::{
    error::{ApiResult, AppError},
    files::{self, Content},
    library, playlists,
    security::Auth,
    services::Download,
    state::AppState,
    util::{hex, now_ms, random_bytes},
};
use axum::{
    Json,
    body::Body as Raw,
    extract::{Path, State},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
};
use kara_core::*;
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

/// 準備好的下載保留多久沒人使用就丟掉。只佔記憶體，內容直接從曲庫讀。
const KEEP: Duration = Duration::from_secs(24 * 3600);
const MAX_READY: usize = 50;
pub struct Ready {
    file: Download,
    used: Instant,
}

#[derive(serde::Serialize)]
pub struct Exported {
    download_url: String,
    name: String,
    bytes: f64,
    skipped: Vec<Skipped>,
    expires_at: f64,
}
#[derive(serde::Serialize)]
pub struct Skipped {
    song_id: Id,
    error: ApiError,
}
pub async fn export(
    State(app): State<AppState>,
    auth: Auth,
    Body(mut o): Body<ExportOptions>,
) -> ApiResult<(StatusCode, Json<Exported>)> {
    let me = auth.member()?.clone();
    app.limiter.check(&format!("export:{}", me.id), 30, 600.0)?;
    let mut name = None;
    if let Some(p) = o.playlist_id.take() {
        let l = app
            .db
            .read(move |c| {
                let l = playlists::get(c, &p)?;
                if playlists::can_view(&l, Some(&me)) {
                    Ok(l)
                } else {
                    Err(AppError::not_found("playlist"))
                }
            })
            .await?;
        o.song_ids.extend(l.items.into_iter().filter_map(|i| i.song).map(|s| s.id));
        name = Some(l.name);
    }
    let mut seen = HashSet::new();
    o.song_ids.retain(|i| seen.insert(i.clone()));
    if o.song_ids.is_empty() {
        return Err(AppError::invalid("choose at least one song"));
    }
    let ids = o.song_ids.clone();
    // 只接受曲庫索引裡有的編號。
    app.db
        .read(move |c| {
            for i in &ids {
                library::need(c, i)?;
            }
            Ok(())
        })
        .await?;
    // 準備時要讀完所有檔案計算校驗值，一次只做一份。
    let _one = app.exporting.acquire().await.map_err(AppError::internal)?;
    let file = app.services.archives.export(o, name).await?;
    let id = hex(&random_bytes::<16>());
    let out = Exported {
        download_url: format!("/api/v1/exports/{id}"),
        name: file.name.clone(),
        bytes: file.bytes as f64,
        skipped: file
            .skipped
            .iter()
            .map(|(s, e)| Skipped { song_id: s.clone(), error: e.clone() })
            .collect(),
        expires_at: now_ms() + KEEP.as_millis() as f64,
    };
    let mut g = app.exports.lock().unwrap_or_else(|e| e.into_inner());
    g.retain(|_, r| r.used.elapsed() < KEEP);
    if g.len() >= MAX_READY
        && let Some(k) = g.iter().min_by_key(|x| x.1.used).map(|x| x.0.clone())
    {
        g.remove(&k);
    }
    g.insert(id, Ready { file, used: Instant::now() });
    Ok((StatusCode::CREATED, Json(out)))
}
pub async fn download(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    method: Method,
    headers: HeaderMap,
) -> ApiResult<Response> {
    auth.reader()?;
    let f = {
        let mut g = app.exports.lock().unwrap_or_else(|e| e.into_inner());
        let r = g
            .get_mut(&id)
            .filter(|r| r.used.elapsed() < KEEP)
            .ok_or_else(|| AppError::not_found("export"))?;
        r.used = Instant::now();
        r.file.clone()
    };
    // iOS 會自動解壓 application/zip，所以用一般二進位型別。
    let c = Content {
        len: f.bytes,
        etag: format!("\"{id}\""),
        modified: None,
        mime: "application/octet-stream",
        cache: "private, no-cache",
        download: Some(&f.name),
    };
    Ok(match files::plan(&method, &headers, c) {
        Ok((status, h, start, size)) => {
            (status, h, Raw::from_stream((f.open)(start, start + size))).into_response()
        }
        Err(r) => r,
    })
}

pub async fn info(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<ArchiveInfo>> {
    let me = can_keep(&app, &auth)?;
    // 每次都要從磁碟讀完目錄。
    super::imports::limit(&app, me, "archive", 60)?;
    Ok(Json(app.services.archives.inspect(uploads::own(&app, &me.id, &id, true)?, id).await?))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Import {
    #[serde(default)]
    indexes: Vec<u32>,
    on_duplicate: OnDuplicate,
    playlist_name: Option<String>,
}
pub async fn import(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Body(b): Body<Import>,
) -> ApiResult<Json<Vec<Song>>> {
    let me = can_keep(&app, &auth)?.clone();
    // 失敗時檔案留著，可以一直重試；一次只處理一份，其他人都要等。
    super::imports::limit(&app, &me, "archive-import", 30)?;
    if b.playlist_name.is_some() || b.on_duplicate == OnDuplicate::Replace {
        auth.member()?;
    }
    if let Some(n) = &b.playlist_name {
        playlists::name_ok(n)?;
    }
    let path = uploads::own(&app, &me.id, &id, true)?;
    let (a, folder) = (app.clone(), uploads::dir(&app, &id)?);
    // 中途關掉網頁也會做完；大檔要好幾分鐘。
    let work = tokio::spawn(async move {
        let r = a
            .services
            .archives
            .import(path, b.indexes, b.on_duplicate, Some(me.id.clone()))
            .await?;
        for (i, e) in &r.failed {
            tracing::warn!("archive song {i}: {e}");
        }
        if r.songs.is_empty() {
            return Err(r
                .failed
                .into_iter()
                .next()
                .map_or_else(|| AppError::invalid("the archive is empty"), |f| AppError(f.1)));
        }
        let mut out = vec![];
        for s in &r.songs {
            if let Some(s) = library::reindex(&a.db, &a.library(), s).await? {
                a.song_changed(&s);
                out.push(s);
            }
        }
        if let Some(n) = b.playlist_name {
            let l =
                a.make_playlist(&me, &n, out.iter().map(|s| (s.id.clone(), 0)).collect()).await?;
            a.playlist_changed(&l);
        }
        // 有歌曲失敗時留著上傳檔，可以再試。
        if r.failed.is_empty() {
            let _ = tokio::fs::remove_dir_all(folder).await;
        }
        Ok(out)
    });
    Ok(Json(work.await.map_err(AppError::internal)??))
}
