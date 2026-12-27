//! Invitation links and connection checks.
use super::Q;
use crate::{
    error::{ApiResult, AppError},
    security::Auth,
    state::AppState,
    tunnel,
    util::random_bytes,
};
use axum::{
    Json,
    body::{Body, Bytes},
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use kara_core::*;

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Start {
    download: bool,
}
pub async fn status(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<LinkStatus>> {
    auth.owner()?;
    Ok(Json(app.tunnel.status()))
}
pub async fn start(
    State(app): State<AppState>,
    auth: Auth,
    b: Option<Json<Start>>,
) -> ApiResult<Json<LinkStatus>> {
    let me = auth.owner()?;
    app.limiter.check(&format!("link:{}", me.id), 6, 600.0)?;
    Ok(Json(tunnel::start(&app, b.is_some_and(|b| b.0.download)).await?))
}
pub async fn stop(State(app): State<AppState>, auth: Auth) -> ApiResult<StatusCode> {
    auth.owner()?;
    app.tunnel.stop(&app);
    Ok(StatusCode::NO_CONTENT)
}
pub async fn check(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<AddressCheck>> {
    let me = auth.owner()?;
    app.limiter.check(&format!("link-check:{}", me.id), 20, 60.0)?;
    let url = app
        .settings()
        .network
        .public_url
        .clone()
        .ok_or_else(|| AppError::not_found("public_url"))?;
    let began = std::time::Instant::now();
    let problem = tunnel::ask(&app, &url, false).await.err();
    Ok(Json(AddressCheck { url, problem, latency_ms: began.elapsed().as_secs_f64() * 1000.0 }))
}

#[derive(serde::Deserialize)]
pub struct Ping {
    #[serde(default)]
    n: String,
}
#[derive(serde::Serialize)]
pub struct Proof {
    proof: String,
}
pub async fn ping(State(app): State<AppState>, Q(q): Q<Ping>) -> ApiResult<Json<Proof>> {
    if q.n.is_empty() || q.n.len() > 64 || !q.n.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(AppError::invalid("n must be 1-64 letters or digits"));
    }
    Ok(Json(Proof { proof: app.tunnel.proof(&q.n) }))
}

const SPEED_MAX: usize = 4_000_000;
#[derive(serde::Deserialize)]
pub struct Speed {
    bytes: Option<usize>,
}
/// Sends a small block of random data repeatedly, so it measures the network, not the disk.
pub async fn speed(State(app): State<AppState>, auth: Auth, Q(q): Q<Speed>) -> ApiResult<Response> {
    if !auth.peer.local {
        app.limiter.check(&format!("speed:{}", auth.key()), 10, 300.0)?;
        // Do not let strangers use up the host's upload bandwidth.
        if auth.profile.is_none() && auth.peer.outside() {
            app.limiter.check("speed:strangers", 40, 600.0)?;
        }
    }
    let n = q.bytes.unwrap_or(SPEED_MAX).clamp(1, SPEED_MAX);
    let block = Bytes::from(random_bytes::<65_536>().to_vec());
    let parts = (0..n.div_ceil(block.len()))
        .map(move |i| Ok::<_, std::io::Error>(block.slice(..block.len().min(n - i * block.len()))));
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_LENGTH, n.to_string()),
        ],
        Body::from_stream(futures_util::stream::iter(parts)),
    )
        .into_response())
}
