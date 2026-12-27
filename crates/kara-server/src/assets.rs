//! Frontend static files: release builds embed web/dist, and during development requests can be
//! forwarded to Vite.
use crate::{error::AppError, state::AppState};
use axum::{
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{Html, IntoResponse, Response},
};
use base64::Engine;
use sha2::Digest;

#[derive(rust_embed::RustEmbed)]
#[folder = "$CARGO_MANIFEST_DIR/../../web/dist"]
#[allow_missing = true]
struct Dist;

const MISSING: &str = r#"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>The server is running</title>
<style>body{background:#0c0c0d;color:#e8e8ea;font:16px/1.7 system-ui,sans-serif;max-width:640px;margin:12vh auto;padding:0 20px}a{color:#9ccaff}code{background:#1b1b1e;padding:2px 6px;border-radius:4px}</style>
<h1>The server is running</h1><p>This build does not contain the web app. Run <code>pnpm build</code> in <code>web</code> and compile again, or start with <code>--dev-proxy http://localhost:5173</code>.</p><p><a href="/api/v1/docs">API reference</a></p>"#;

/// Allows only the app's own code; inline scripts in index.html are allowed by hash. `desktop`: the
/// desktop app's windows additionally need to connect to Tauri's IPC.
fn csp(html: &str, desktop: bool) -> String {
    let mut hashes = String::new();
    let mut rest = html;
    while let Some(i) = rest.find("<script") {
        rest = &rest[i..];
        let (Some(open), Some(end)) = (rest.find('>'), rest.find("</script>")) else { break };
        if open < end && !rest[..open].contains(" src=") {
            hashes += &format!(
                " 'sha256-{}'",
                base64::engine::general_purpose::STANDARD
                    .encode(sha2::Sha256::digest(&rest.as_bytes()[open + 1..end]))
            );
        }
        rest = &rest[end + 9..];
    }
    let ipc = if desktop { " ipc: http://ipc.localhost" } else { "" };
    format!(
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval' blob:{hashes}; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https:; media-src 'self' blob:; font-src 'self' data:; connect-src 'self' ws: wss: blob: data:{ipc}; worker-src 'self' blob:; object-src 'none'; base-uri 'self'; frame-ancestors 'self'; form-action 'self'"
    )
}

pub async fn serve(State(app): State<AppState>, req: Request) -> Response {
    if !matches!(*req.method(), Method::GET | Method::HEAD) {
        return AppError::not_found("route").into_response();
    }
    if let Some(base) = &app.cfg.dev_proxy {
        return proxy(base, req).await.unwrap_or_else(|e| {
            AppError::new(kara_core::ErrorCode::Offline, format!("dev server: {e}")).into_response()
        });
    }
    let path = percent_encoding::percent_decode_str(req.uri().path().trim_start_matches('/'))
        .decode_utf8_lossy()
        .into_owned();
    let name = if path.is_empty() { "index.html" } else { path.as_str() };
    if name != "index.html"
        && let Some(f) = Dist::get(name)
    {
        let etag = format!("\"{}\"", crate::util::hex(&f.metadata.sha256_hash()[..12]));
        let mut h = HeaderMap::new();
        // Vite file names contain hashes and can be cached permanently.
        h.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static(if name.starts_with("assets/") {
                "public, max-age=31536000, immutable"
            } else {
                "public, no-cache"
            }),
        );
        if let Ok(v) = HeaderValue::from_str(&etag) {
            h.insert(header::ETAG, v);
        }
        if req.headers().get(header::IF_NONE_MATCH).is_some_and(|v| v.as_bytes() == etag.as_bytes())
        {
            return (StatusCode::NOT_MODIFIED, h).into_response();
        }
        let mime = if name.ends_with(".webmanifest") {
            "application/manifest+json".into()
        } else {
            mime_guess::from_path(name).first_or_octet_stream().to_string()
        };
        if let Ok(v) = HeaderValue::from_str(&mime) {
            h.insert(header::CONTENT_TYPE, v);
        }
        return (h, Body::from(f.data)).into_response();
    }
    // Return 404 for missing asset files instead of substituting index.html.
    if name.starts_with("assets/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(index) = Dist::get("index.html") else { return Html(MISSING).into_response() };
    let html = String::from_utf8_lossy(&index.data).into_owned();
    let mut r = Html(html.clone()).into_response();
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    if let Ok(v) = HeaderValue::from_str(&csp(&html, app.cfg.embedded)) {
        r.headers_mut().insert(header::CONTENT_SECURITY_POLICY, v);
    }
    r
}

/// Forwards page requests to Vite. The browser connects the hot reload WebSocket to Vite directly.
async fn proxy(base: &str, req: Request) -> reqwest::Result<Response> {
    static CLIENT: std::sync::LazyLock<reqwest::Client> = std::sync::LazyLock::new(|| {
        reqwest::Client::builder().no_proxy().build().unwrap_or_default()
    });
    let url = format!(
        "{}{}",
        base.trim_end_matches('/'),
        req.uri().path_and_query().map_or("/", |p| p.as_str())
    );
    let mut out = CLIENT.request(req.method().clone(), url);
    for k in [header::ACCEPT, header::IF_NONE_MATCH] {
        if let Some(v) = req.headers().get(&k) {
            out = out.header(k, v);
        }
    }
    let r = out.send().await?;
    let mut res = Response::builder().status(r.status());
    for k in [header::CONTENT_TYPE, header::ETAG, header::CACHE_CONTROL] {
        if let Some(v) = r.headers().get(&k) {
            res = res.header(k, v);
        }
    }
    Ok(res
        .body(Body::from_stream(r.bytes_stream()))
        .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn inline_scripts_are_hashed() {
        let p = super::csp(
            "<script>a()</script><script type=\"module\" src=\"/x.js\"></script>",
            false,
        );
        assert_eq!(p.matches("sha256-").count(), 1);
    }
    #[test]
    fn only_the_desktop_app_may_use_ipc() {
        assert!(!super::csp("", false).contains("ipc"));
        assert!(super::csp("", true).contains("data: ipc: http://ipc.localhost;"));
    }
}
