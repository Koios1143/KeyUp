//! REST route table.
pub mod accounts;
pub mod archives;
pub mod backgrounds;
pub mod backup;
pub mod compute;
pub mod imports;
pub mod link;
pub mod music_servers;
pub mod openapi;
pub mod performances;
pub mod playlists;
pub mod reviews;
pub mod rooms;
pub mod skins;
pub mod songs;
pub mod system;
pub mod takes;
pub mod upkeep;
pub mod uploads;

use crate::{error::AppError, state::AppState, ws};
use axum::{
    Router,
    extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Request, rejection::JsonRejection},
    http::request::Parts,
    response::IntoResponse,
    routing::{any, delete, get, patch, post, put},
};

/// JSON body with a consistent error format.
pub struct Body<T>(pub T);
impl<T: serde::de::DeserializeOwned, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = AppError;
    async fn from_request(req: Request, s: &S) -> Result<Self, AppError> {
        axum::Json::<T>::from_request(req, s)
            .await
            .map(|j| Self(j.0))
            .map_err(|e: JsonRejection| AppError::invalid(e.body_text()))
    }
}
/// Query parameters with a consistent error format.
pub struct Q<T>(pub T);
impl<T: serde::de::DeserializeOwned, S: Send + Sync> FromRequestParts<S> for Q<T> {
    type Rejection = AppError;
    async fn from_request_parts(p: &mut Parts, s: &S) -> Result<Self, AppError> {
        axum::extract::Query::<T>::from_request_parts(p, s)
            .await
            .map(|q| Self(q.0))
            .map_err(|e| AppError::invalid(e.body_text()))
    }
}

pub fn router() -> Router<AppState> {
    let big = || DefaultBodyLimit::max(16 << 20);
    Router::new()
        .route("/info", get(system::info))
        .route("/link", get(link::status).post(link::start).delete(link::stop))
        .route("/link/check", post(link::check))
        .route("/ping", get(link::ping))
        .route("/speed", get(link::speed))
        .route("/setup", get(system::setup_status).post(system::setup))
        .route("/hardware", get(system::hardware))
        .route("/settings", get(system::settings).patch(system::patch_settings))
        .route("/settings/scenes", get(system::scenes).post(system::switch_scene))
        .route("/models", get(system::models))
        .route("/models/{id}", delete(system::remove_model))
        .route("/models/{id}/download", post(system::download_model).delete(system::cancel_model))
        .route("/models/tiers", get(system::tiers))
        .route("/models/options", get(system::model_options))
        .route("/models/plan", post(system::plan_models))
        .route("/models/install", post(system::install_models))
        .route(
            "/models/folder",
            get(system::model_folder).put(system::move_models).delete(system::cancel_move),
        )
        .route("/models/folder/check", post(system::check_model_folder))
        .route("/models/python-env/repair", post(system::repair_python))
        .route("/tools", get(upkeep::tools))
        .route("/tools/{id}/update", post(upkeep::update_tool))
        .route("/tools/{id}/rollback", post(upkeep::rollback_tool))
        .route("/library/rescan", post(upkeep::rescan))
        .route("/storage", get(upkeep::storage))
        .route("/backup", get(backup::download))
        .route("/backup/copies", get(backup::copies))
        .route("/backup/preview", post(backup::upload).layer(DefaultBodyLimit::disable()))
        .route("/backup/preview/{id}", get(backup::preview))
        .route("/backup/restore", post(backup::restore))
        .route("/backup/undo", post(backup::undo))
        .route("/tokens", get(upkeep::tokens).post(upkeep::create_token))
        .route("/tokens/{id}", delete(upkeep::delete_token))
        .route("/audio/devices", get(system::audio_devices))
        .route("/audio/status", get(system::audio_status))
        .route("/audio/calibrate", post(system::calibrate))
        .route("/tls", get(system::tls))
        .route("/tls/ca.crt", get(system::ca))
        .route("/qr.svg", get(system::qr))
        .route("/openapi.json", get(openapi::json))
        .route("/docs", get(openapi::docs))
        .route("/songs", get(songs::list))
        .route("/songs/{id}", get(songs::get).patch(songs::patch).delete(songs::delete))
        .route("/songs/{id}/chart", get(songs::chart).put(songs::put_chart).layer(big()))
        .route("/songs/{id}/f0", get(songs::f0))
        .route("/songs/{id}/beats", get(songs::beats))
        .route("/songs/{id}/conflicts", get(songs::conflicts))
        .route("/songs/{id}/conflicts/{cid}", post(songs::resolve_conflict))
        .route("/songs/{id}/review", get(reviews::song_review))
        .route("/songs/{id}/lyrics/search", post(reviews::song_search))
        .route("/songs/{id}/fix", post(reviews::fix).layer(big()))
        .route("/songs/{id}/fix/undo", post(reviews::undo))
        .route("/songs/{id}/report", post(reviews::report))
        .route("/songs/{id}/lyrics/candidates", get(songs::candidates))
        .route("/songs/{id}/lyrics/apply", post(songs::apply_lyrics))
        .route("/songs/{id}/reprocess", post(songs::reprocess))
        .route("/songs/{id}/files/{name}", get(songs::file))
        .route("/songs/{id}/export", get(songs::export))
        .route("/songs/{id}/leaderboard", get(songs::leaderboard))
        .route("/search", get(imports::search))
        .route("/imports", get(imports::list).post(imports::create))
        .route("/imports/{id}", get(imports::get).delete(imports::cancel))
        .route("/imports/{id}/retry", post(imports::retry))
        .route("/imports/{id}/models", post(imports::answer_models))
        .route("/imports/{id}/info", post(imports::info))
        .route("/imports/{id}/confirm", post(reviews::confirm))
        .route("/imports/{id}/search", post(reviews::search))
        .route("/imports/confirm", post(reviews::confirm_many))
        .route("/imports/batch", post(imports::batch).layer(big()))
        .route("/import/cookies", get(upkeep::cookies))
        .route(
            "/import/cookies/{platform}",
            put(upkeep::put_cookies).delete(upkeep::delete_cookies),
        )
        .route("/import/resolve", post(imports::resolve))
        .route("/import/servers", get(music_servers::list).post(music_servers::connect))
        .route("/import/servers/{id}", delete(music_servers::remove))
        .route("/import/servers/{id}/check", post(music_servers::check))
        .route("/import/servers/{id}/covers/{cover}", get(music_servers::cover))
        .route("/import/plex", post(music_servers::plex_start))
        .route("/import/plex/{id}", get(music_servers::plex_poll))
        .route("/uploads", post(imports::upload).layer(DefaultBodyLimit::disable()))
        .route("/uploads/resumable", post(uploads::create))
        .route("/uploads/{id}", get(uploads::get).put(uploads::put).delete(uploads::remove))
        .route("/songs/export", post(archives::export))
        .route("/exports/{id}", get(archives::download))
        .route("/archives/{id}", get(archives::info))
        .route("/archives/{id}/import", post(archives::import))
        .route("/playlists", get(playlists::list).post(playlists::create))
        .route(
            "/playlists/{id}",
            get(playlists::get).patch(playlists::patch).delete(playlists::delete),
        )
        .route("/playlists/{id}/items", post(playlists::add).patch(playlists::reorder))
        .route(
            "/playlists/{id}/items/{item}",
            axum::routing::patch(playlists::patch_item).delete(playlists::remove_item),
        )
        .route("/profiles", get(accounts::list).post(accounts::create))
        .route(
            "/profiles/{id}",
            get(accounts::get).patch(accounts::admin_patch).delete(accounts::admin_delete),
        )
        .route("/profiles/{id}/avatar", get(accounts::avatar))
        .route("/profiles/{id}/banner", get(accounts::banner))
        .route("/profiles/{id}/stats", get(accounts::stats))
        .route("/profiles/{id}/performances", get(accounts::history))
        .route("/profiles/{id}/badges", get(accounts::badges))
        .route("/auth/login", post(accounts::login))
        .route("/guests", get(accounts::local_guests).post(accounts::add_local_guest))
        .route("/guests/{id}", patch(accounts::rename_local_guest))
        .route("/auth/guest", get(accounts::next_guest).post(accounts::guest))
        .route("/auth/logout", post(accounts::logout))
        .route("/me", get(accounts::me).patch(accounts::patch_me))
        .route("/me/avatar", put(accounts::put_avatar).delete(accounts::delete_avatar).layer(big()))
        .route("/me/banner", put(accounts::put_banner).delete(accounts::delete_banner).layer(big()))
        .route(
            "/me/favorites/{song_id}",
            put(accounts::add_favorite).delete(accounts::remove_favorite),
        )
        .route("/performances", post(performances::create).layer(big()))
        .route("/performances/{id}", get(performances::get).delete(performances::delete))
        .route("/performances/{id}/take", get(takes::take))
        .route("/performances/{id}/voice", get(takes::voice))
        .route("/performances/{id}/stem/{stem}", get(takes::stem))
        .route("/performances/{id}/delay", get(takes::delay))
        .route("/performances/{id}/mix", post(takes::mix))
        .route("/performances/{id}/mixes/{file}", get(takes::mixed))
        .route(
            "/performances/{id}/recording",
            get(performances::recording)
                .put(performances::put_recording)
                .delete(performances::delete_recording)
                .layer(DefaultBodyLimit::disable()),
        )
        .route("/compute/pair", post(compute::pair).delete(compute::unpair))
        .route("/compute/status", get(compute::status))
        .route("/compute/jobs", post(compute::submit).delete(compute::cancel_key))
        .route("/compute/jobs/{id}", get(compute::job).delete(compute::cancel))
        .route("/compute/jobs/{id}/events", get(compute::events))
        .route("/compute/jobs/{id}/models", post(compute::answer_models))
        .route("/compute/jobs/{id}/info", post(compute::info))
        .route("/compute/jobs/{id}/confirm", post(compute::confirm))
        .route("/compute/jobs/{id}/search", post(compute::search))
        .route("/compute/jobs/{id}/archive", get(compute::job_archive))
        .route("/compute/uploads", post(compute::new_upload))
        .route(
            "/compute/uploads/{id}",
            get(compute::get_upload).put(compute::put_upload).layer(DefaultBodyLimit::disable()),
        )
        .route("/compute/playlists", get(compute::playlists))
        .route("/compute/playlists/{id}/songs", get(compute::playlist_songs))
        .route("/compute/songs", get(compute::songs).post(compute::store))
        .route("/compute/songs/{id}/archive", get(compute::song_archive))
        .route("/compute/songs/{id}/confirm", post(compute::song_confirm))
        .route("/compute/songs/{id}/cover", get(compute::song_cover))
        .route("/compute/library", get(compute::library).delete(compute::leave_library))
        .route("/compute/library/sync", post(compute::sync_library))
        .route(
            "/compute/host",
            get(compute::host).post(compute::connect).delete(compute::disconnect),
        )
        .route("/compute/hosts", get(compute::hosts))
        .route("/compute/host/playlists", get(compute::host_playlists))
        .route(
            "/compute/host/sync",
            get(compute::sync).post(compute::start_sync).delete(compute::stop_sync),
        )
        .route("/compute/share", get(compute::share).patch(compute::patch_share))
        .route("/compute/share/code", post(compute::new_code))
        .route("/compute/share/clients/{id}", delete(compute::revoke))
        .route(
            "/backgrounds",
            get(backgrounds::list)
                .post(backgrounds::add)
                .patch(backgrounds::reorder)
                .layer(DefaultBodyLimit::disable()),
        )
        .route("/backgrounds/{id}", delete(backgrounds::remove))
        .route("/backgrounds/{id}/file", get(backgrounds::file))
        .route("/skins", get(skins::list).post(skins::import).layer(DefaultBodyLimit::disable()))
        .route("/skins/new", post(skins::create))
        .route("/skins/{id}", patch(skins::patch).delete(skins::remove).layer(big()))
        .route("/skins/{id}/css", get(skins::css))
        .route("/skins/{id}/export", get(skins::export))
        .route(
            "/skins/{id}/files/{folder}/{name}",
            put(skins::put_file).delete(skins::delete_file).layer(DefaultBodyLimit::disable()),
        )
        .route("/skins/{id}/at/{rev}/{*path}", get(skins::file))
        .route("/rooms", get(rooms::list).post(rooms::create))
        .route("/rooms/{code}", get(rooms::get).delete(rooms::delete))
        .route("/rooms/{code}/chain", get(rooms::chain))
        .route("/rooms/{code}/recorded", get(rooms::recorded))
        .route("/rooms/{code}/pause", post(rooms::pause))
        .route("/rooms/{code}/code", post(rooms::renew_code))
        .route("/ws", any(ws::upgrade))
        .route("/mic", any(crate::phone_mics::upgrade))
        .fallback(|| async { AppError::not_found("route").into_response() })
        .method_not_allowed_fallback(|| async {
            (
                axum::http::StatusCode::METHOD_NOT_ALLOWED,
                axum::Json(AppError::invalid("method not allowed").0),
            )
                .into_response()
        })
}
