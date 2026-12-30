//! HTTP, WebSocket, rooms and accounts. Can run on its own, or be embedded in the desktop app with
//! [`run`].
pub mod adapters;
pub mod api;
pub mod assets;
pub mod backup;
pub mod badges;
pub mod compute;
pub mod config;
pub mod containers;
pub mod cookies;
pub mod db;
pub mod demo;
pub mod error;
pub mod events;
pub mod files;
pub mod images;
pub mod library;
pub mod model_folder;
pub mod music_servers;
pub mod net;
pub mod performances;
pub mod phone_mics;
pub mod playlists;
pub mod profiles;
pub mod recording;
pub mod rooms;
pub mod search;
pub mod security;
pub mod services;
pub mod settings;
pub mod skins;
pub mod state;
pub mod tls;
pub mod tunnel;
pub mod util;
pub mod ws;

use anyhow::Context;
use axum::{
    Router,
    http::{HeaderName, HeaderValue, Method, header},
    middleware,
    response::IntoResponse,
};
pub use config::{DemoOptions, Range, ServerConfig};
use state::{App, AppState};
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tower_http::{
    compression::{
        CompressionLayer,
        predicate::{NotForContentType, Predicate, SizeAbove},
    },
    cors::{AllowOrigin, CorsLayer},
};

/// A running server.
pub struct ServerHandle {
    app: AppState,
}
impl ServerHandle {
    pub fn addr(&self) -> Option<SocketAddr> {
        self.app.net.address(false)
    }
    pub fn https_addr(&self) -> Option<SocketAddr> {
        self.app.net.address(true)
    }
    /// The URL for opening the interface on this computer.
    pub fn local_url(&self) -> String {
        self.app.net.local_url().unwrap_or_default()
    }
    pub fn info(&self) -> kara_core::ServerInfo {
        api::system::server_info(&self.app)
    }
    /// The one-time setup code while not yet set up; the host screen can show it for a remote
    /// device to enter.
    pub fn setup_code(&self) -> Option<String> {
        self.app.setup_code()
    }
    pub fn state(&self) -> &AppState {
        &self.app
    }
    /// Stop accepting connections, tell WebSockets to close, save, then return.
    pub async fn shutdown(self) {
        self.app.shutdown.cancel();
        net::stop(&self.app);
        self.app.tasks.close();
        if tokio::time::timeout(Duration::from_secs(8), self.app.tasks.wait()).await.is_err() {
            tracing::warn!("some connections did not close in time");
        }
        self.app.save_rooms().await;
        self.app.services.imports.shutdown().await;
        // The router holds the app. Unless it is released, the database stays open and the same
        // process cannot restart cleanly.
        self.app.net.set_router(None);
    }
}

pub fn router(app: &AppState) -> Router {
    let compress = CompressionLayer::new().compress_when(
        SizeAbove::new(1024)
            .and(NotForContentType::const_new("audio/"))
            .and(NotForContentType::const_new("video/"))
            .and(NotForContentType::const_new("image/"))
            .and(NotForContentType::const_new("font/"))
            .and(NotForContentType::const_new("application/octet-stream"))
            .and(NotForContentType::const_new("text/event-stream")),
    );
    let mut r = Router::new()
        .nest("/api/v1", api::router())
        .route(
            "/api/{*rest}",
            axum::routing::any(|| async { error::AppError::not_found("route").into_response() }),
        )
        .fallback(assets::serve)
        .with_state(app.clone())
        .layer(compress);
    // Cross-origin access is fully closed by default; only explicitly listed origins are
    // exceptions.
    let origins: Vec<HeaderValue> =
        app.cfg.allow_origins.iter().filter_map(|o| o.parse().ok()).collect();
    if !origins.is_empty() {
        r = r.layer(
            CorsLayer::new()
                .allow_origin(AllowOrigin::list(origins))
                .allow_credentials(true)
                .allow_methods([
                    Method::GET,
                    Method::POST,
                    Method::PUT,
                    Method::PATCH,
                    Method::DELETE,
                ])
                .allow_headers([
                    header::AUTHORIZATION,
                    header::CONTENT_TYPE,
                    header::RANGE,
                    header::IF_MATCH,
                    HeaderName::from_static("x-setup-code"),
                ])
                .expose_headers([header::CONTENT_RANGE, header::ETAG, header::ACCEPT_RANGES]),
        );
    }
    r.layer(middleware::from_fn_with_state(app.clone(), security::guard))
}

pub async fn run(mut cfg: ServerConfig) -> anyhow::Result<ServerHandle> {
    // Switching to aws-lc requires NASM and CMake, which would make installing from source harder
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    if cfg.demo.is_some() {
        cfg.data_dir = cfg.data_dir.join("demo");
        cfg.mdns = false;
    }
    std::fs::create_dir_all(&cfg.data_dir)
        .with_context(|| format!("cannot create the folder {}", cfg.data_dir.display()))?;
    cfg.data_dir = std::path::absolute(&cfg.data_dir)?;
    let mut settings = match &cfg.demo {
        Some(d) if !settings::file(&cfg).exists() || d.setup => {
            demo::settings(settings::default_library(&cfg), d.setup)
        }
        _ => settings::load(&cfg)?,
    };
    settings::repair(&cfg, &mut settings)?;
    let db_file = cfg.data_dir.join(if cfg.demo.as_ref().is_some_and(|d| d.setup) {
        "setup.db"
    } else {
        "karaoke.db"
    });
    if cfg.demo.as_ref().is_some_and(|d| d.setup) {
        for x in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{x}", db_file.display()));
        }
    }
    let db = db::Db::open(&db_file)?;
    db.write_sync(profiles::purge)?;
    let library = std::path::PathBuf::from(&settings.library_path);
    if let Err(e) = std::fs::create_dir_all(&library) {
        tracing::error!("cannot use the library folder {}: {e}", library.display());
    }
    if let Some(d) = &cfg.demo {
        demo::seed(&db, &library, d.setup)?;
        demo::seed_server(&cfg.data_dir)?;
    }
    let mut services = match (cfg.services.clone(), &cfg.demo) {
        (Some(s), _) => s,
        (None, Some(d)) => services::Services {
            link: Arc::new(adapters::Cloudflared::new(
                &cfg.data_dir,
                Arc::new(services::Unavailable::default()),
            )),
            imports: demo::fakes::DemoImports::new(library, Duration::from_millis(350)),
            search: Arc::new(demo::fakes::DemoSearch),
            models: Arc::new(demo::fakes::DemoModels::default()),
            audio: Arc::new(demo::audio::DemoAudio::new(d.native_audio)),
            archives: adapters::LazyArchives::new(cfg.clone(), settings.clone()),
            takes: adapters::takes(&cfg, &settings),
            lyrics: Arc::new(services::BasicLyrics),
        },
        (None, None) => adapters::connect(&cfg, &settings).await,
    };
    let remote = compute::remote::Remote::new(&services, db.clone(), &cfg.data_dir, &settings);
    services.imports = remote.clone();
    remote.start().await;
    let rooms = rooms::Rooms::restore(&db, &settings)?;
    let voices = rooms::Voices::default();
    for (id, fx) in db.write_sync(profiles::all_fx)? {
        voices.set(&id, Some(fx));
    }
    voices.set_limits(db.write_sync(profiles::queue_limits)?);
    let app: AppState = Arc::new(App::new(cfg, db, settings, rooms, voices, services, remote));
    let a = Arc::downgrade(&app);
    app.services.imports.watch_songs(Arc::new(move |s| {
        a.upgrade().is_some_and(|a| a.rooms.all().iter().any(|r| r.lock().sings(s)))
    }));
    let a = Arc::downgrade(&app);
    app.remote.watch_rooms(Arc::new(move |s| {
        a.upgrade().is_none_or(|a| {
            let now = util::now_ms();
            a.rooms
                .all()
                .iter()
                .any(|r| r.lock().last_seen(s, now).is_some_and(|t| now - t < 3_600_000.0))
        })
    }));
    app.sync_rooms();
    app.net.set_router(Some(router(&app)));
    if !net::apply(&app).await {
        anyhow::bail!(
            "cannot open the port, another server may be running; choose another one with --port"
        );
    }

    app.spawn(app.clone().run_room_clock());
    app.spawn(events::imports(app.clone()));
    app.spawn(events::info(app.clone()));
    app.spawn(events::native_audio(app.clone()));
    app.spawn(net::watch(app.clone()));
    app.spawn(maintenance(app.clone()));
    if app.cfg.demo.is_some() {
        app.spawn(demo::render_media(app.clone()));
    }
    app.rooms.local().poke.notify_one();
    if app.cfg.headless
        && let Some(c) = app.setup_code()
    {
        state::print_setup_code(&c);
    }
    Ok(ServerHandle { app })
}

/// Rebuild the index at startup, then clear expired sign-ins and uploaded files every hour.
async fn maintenance(app: AppState) {
    let _ = tokio::task::spawn_blocking(search::warm_up).await;
    events::prune_waiting(&app, util::now_ms()).await;
    match app.scan_library(false).await {
        Ok(n) => tracing::info!("the library has {n} songs"),
        Err(e) => tracing::error!("cannot scan the library: {e}"),
    }
    match library::complete_songs(&app).await {
        Ok(0) => {}
        Ok(n) => tracing::info!("added the melody outline of {n} songs"),
        Err(e) => tracing::error!("cannot add melody outlines: {e}"),
    }
    let mut every = tokio::time::interval(Duration::from_secs(3600));
    loop {
        tokio::select! { _ = app.shutdown.cancelled() => return, _ = every.tick() => {} }
        if let Err(e) = app.db.write(profiles::purge).await {
            tracing::warn!("purge: {e}");
        }
        app.services.imports.housekeeping().await;
        events::prune_waiting(&app, util::now_ms()).await;
        if let Err(e) = library::remove_expired(&app, util::now_ms()).await {
            tracing::warn!("temporary songs: {e}");
        }
        match app.db.write(|c| compute::share::purge(c, util::now_ms())).await {
            Ok(v) => {
                for id in v {
                    if let Ok(d) = api::uploads::dir(&app, &id) {
                        let _ = tokio::fs::remove_dir_all(d).await;
                    }
                }
            }
            Err(e) => tracing::warn!("compute jobs: {e}"),
        }
        let a = app.clone();
        if let Ok(Err(e)) =
            tokio::task::spawn_blocking(move || backup::daily(&a, util::now_ms())).await
        {
            tracing::warn!("daily backup: {e}");
        }
        let (a, lib) = (app.clone(), app.library());
        // Do not delete recordings when the list cannot be read.
        // Once a guest leaves, their scores are no longer credited to them and nobody can delete
        // their recordings, so those are cleared too.
        if let Err(e) = app.db.write(|c| Ok(c.execute("UPDATE performances SET recording=NULL,voice=NULL WHERE recording IS NOT NULL AND profile_id IS NULL", [])?)).await { tracing::warn!("recordings of guests: {e}"); }
        let kept = app
            .db
            .read(|c| {
                Ok(c.prepare("SELECT recording FROM performances WHERE recording IS NOT NULL")?
                    .query_map([], |r| r.get::<_, String>(0))?
                    .collect::<Result<std::collections::HashSet<_>, _>>()?)
            })
            .await
            .ok();
        // The order cannot be reversed: restoring writes the backup first and only then removes the
        // scores from the database.
        let kept = kept.and_then(|mut k| {
            backup::recordings(&app.cfg.data_dir).ok().map(|r| {
                k.extend(r);
                k
            })
        });
        let _ = tokio::task::spawn_blocking(move || {
            api::uploads::clean(&a, kept);
            api::takes::prune(&a);
            for e in std::fs::read_dir(lib)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with(".trash-"))
            {
                let _ = std::fs::remove_dir_all(e.path());
            }
        })
        .await;
    }
}
