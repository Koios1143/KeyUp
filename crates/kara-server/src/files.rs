//! 檔案回應：Range、ETag、Last-Modified、條件式請求。影音拖曳需要這些。
use crate::error::{ApiResult, AppError};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use std::{
    io::SeekFrom,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

/// 解析單一範圍。Ok(None) 代表忽略 Range，回整個檔案；Err 代表範圍無法滿足。
#[allow(clippy::result_unit_err)]
pub fn parse_range(v: &str, len: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(spec) = v.trim().strip_prefix("bytes=") else { return Ok(None) };
    // 多重範圍很少用到，回整個檔案是合規的做法。
    if spec.contains(',') {
        return Ok(None);
    }
    let Some((a, b)) = spec.trim().split_once('-') else { return Ok(None) };
    let (start, end) = match (a.trim(), b.trim()) {
        ("", "") => return Ok(None),
        ("", n) => {
            let Ok(n) = n.parse::<u64>() else { return Ok(None) };
            if n == 0 || len == 0 {
                return Err(());
            }
            (len.saturating_sub(n), len - 1)
        }
        (s, e) => {
            let Ok(s) = s.parse::<u64>() else { return Ok(None) };
            let e = if e.is_empty() {
                u64::MAX
            } else {
                match e.parse::<u64>() {
                    Ok(e) => e,
                    Err(_) => return Ok(None),
                }
            };
            if e < s {
                return Ok(None);
            }
            if s >= len {
                return Err(());
            }
            (s, e.min(len - 1))
        }
    };
    Ok(Some((start, end)))
}

/// 要送出的內容。`cache` 為 Cache-Control；`download` 有值時瀏覽器會存成這個檔名。
pub struct Content<'a> {
    pub len: u64,
    pub etag: String,
    pub modified: Option<SystemTime>,
    pub mime: &'a str,
    pub cache: &'a str,
    pub download: Option<&'a str>,
}

/// 處理條件式請求與 Range。`Err` 是已經完成的回應；`Ok` 代表還要送出內容：狀態、標頭、起點、長度。
#[allow(clippy::result_large_err)]
pub fn plan(
    method: &Method,
    headers: &HeaderMap,
    c: Content<'_>,
) -> Result<(StatusCode, HeaderMap, u64, u64), Response> {
    let (len, etag) = (c.len, c.etag);
    let get = |k: header::HeaderName| headers.get(k).and_then(|v| v.to_str().ok());
    let mut h = HeaderMap::new();
    let mut set = |k: header::HeaderName, v: &str| {
        if let Ok(v) = HeaderValue::from_str(v) {
            h.insert(k, v);
        }
    };
    set(header::ETAG, &etag);
    set(header::ACCEPT_RANGES, "bytes");
    set(header::CACHE_CONTROL, c.cache);
    if let Some(m) = c.modified {
        set(
            header::LAST_MODIFIED,
            &chrono::DateTime::<chrono::Utc>::from(m)
                .format("%a, %d %b %Y %H:%M:%S GMT")
                .to_string(),
        );
    }
    if get(header::IF_NONE_MATCH).is_some_and(|v| {
        v.split(',').any(|t| t.trim().trim_start_matches("W/") == etag || t.trim() == "*")
    }) {
        return Err((StatusCode::NOT_MODIFIED, h).into_response());
    }
    set(header::CONTENT_TYPE, c.mime);
    if let Some(n) = c.download {
        set(
            header::CONTENT_DISPOSITION,
            &format!(
                "attachment; filename=\"song.kara\"; filename*=UTF-8''{}",
                percent_encoding::utf8_percent_encode(n, percent_encoding::NON_ALPHANUMERIC)
            ),
        );
    }
    // If-Range 不符代表檔案已換，要回整份。
    let fresh = get(header::IF_RANGE).is_none_or(|v| v == etag);
    let range = match get(header::RANGE).filter(|_| fresh).map(|v| parse_range(v, len)) {
        Some(Err(())) => {
            set(header::CONTENT_RANGE, &format!("bytes */{len}"));
            return Err((StatusCode::RANGE_NOT_SATISFIABLE, h).into_response());
        }
        Some(Ok(r)) => r,
        None => None,
    };
    let (status, start, size) = match range {
        Some((a, b)) => {
            set(header::CONTENT_RANGE, &format!("bytes {a}-{b}/{len}"));
            (StatusCode::PARTIAL_CONTENT, a, b - a + 1)
        }
        None => (StatusCode::OK, 0, len),
    };
    set(header::CONTENT_LENGTH, &size.to_string());
    if method == Method::HEAD {
        return Err((status, h).into_response());
    }
    Ok((status, h, start, size))
}
/// `cache` 為 Cache-Control 內容。
pub async fn serve(
    path: &Path,
    method: &Method,
    headers: &HeaderMap,
    mime: &str,
    cache: &str,
) -> ApiResult<Response> {
    let mut f = tokio::fs::File::open(path).await?;
    let meta = f.metadata().await?;
    if !meta.is_file() {
        return Err(AppError::not_found("file"));
    }
    let modified = meta.modified().ok();
    let stamp =
        modified.and_then(|m| m.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
    let c = Content {
        len: meta.len(),
        etag: format!("\"{:x}-{stamp:x}\"", meta.len()),
        modified,
        mime,
        cache,
        download: None,
    };
    let (status, h, start, size) = match plan(method, headers, c) {
        Ok(p) => p,
        Err(r) => return Ok(r),
    };
    if start > 0 {
        f.seek(SeekFrom::Start(start)).await?;
    }
    Ok((status, h, Body::from_stream(ReaderStream::with_capacity(f.take(size), 64 * 1024)))
        .into_response())
}

/// 依副檔名決定 MIME，只允許媒體檔。
pub fn media_mime(name: &str) -> Option<&'static str> {
    Some(match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "flac" => "audio/flac",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" | "aac" => "audio/mp4",
        "ogg" | "oga" => "audio/ogg",
        "opus" => "audio/ogg",
        "weba" => "audio/webm",
        "mp4" | "m4v" | "mov" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "avif" => "image/avif",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-99", 1000), Ok(Some((0, 99))));
        assert_eq!(parse_range("bytes=900-", 1000), Ok(Some((900, 999))));
        assert_eq!(parse_range("bytes=-100", 1000), Ok(Some((900, 999))));
        assert_eq!(parse_range("bytes=0-99999", 1000), Ok(Some((0, 999))));
        assert_eq!(parse_range("bytes=1000-", 1000), Err(()));
        assert_eq!(parse_range("bytes=5-1", 1000), Ok(None));
        assert_eq!(parse_range("bytes=0-1,5-9", 1000), Ok(None));
        assert_eq!(parse_range("items=0-1", 1000), Ok(None));
    }
}
