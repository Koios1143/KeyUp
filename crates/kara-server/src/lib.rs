//! HTTP、WebSocket、房間與帳號。可單獨執行，也可以用 [`run`] 內嵌在桌面程式裡。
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

/// 執行中的伺服器。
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
    /// 這台電腦開啟介面用的網址。
    pub fn local_url(&self) -> String {
        self.app.net.local_url().unwrap_or_default()
    }
    pub fn info(&self) -> kara_core::ServerInfo {
        api::system::server_info(&self.app)
    }
    /// 尚未設定時的一次性設定碼，主機畫面可以顯示給遠端裝置輸入。
    pub fn setup_code(&self) -> Option<String> {
        self.app.setup_code()
    }
    pub fn state(&self) -> &AppState {
        &self.app
    }
    /// 停止接受新連線、通知 WebSocket 關閉、存檔後返回。
    pub async fn shutdown(self) {
        self.app.shutdown.cancel();
        net::stop(&self.app);
        self.app.tasks.close();
        if tokio::time::timeout(Duration::from_secs(8), self.app.tasks.wait()).await.is_err() {
            tracing::warn!("部分連線沒有在時限內結束");
        }
        self.app.save_rooms().await;
        self.app.services.imports.shutdown().await;
        // 路由握有 app，不放掉的話資料庫會一直開著，同一個程序就不能乾淨地重新啟動。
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
    // 預設完全不開放跨來源；只有明確列出的來源例外。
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
    #[allow(deprecated)] // 改用 aws-lc 需要 NASM 與 CMake，會讓從原始碼安裝變困難
    let _ = rustls::crypto::ring::default_provider().install_default();
    if cfg.demo.is_some() {
        cfg.data_dir = cfg.data_dir.join("demo");
        cfg.mdns = false;
    }
    std::fs::create_dir_all(&cfg.data_dir)
        .with_context(|| format!("無法建立資料夾 {}", cfg.data_dir.display()))?;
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
        tracing::error!("無法使用曲庫資料夾 {}：{e}", library.display());
    }
    if let Some(d) = &cfg.demo {
        demo::seed(&db, &library, d.setup)?;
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
        anyhow::bail!("無法開啟網路埠，可能已有另一個伺服器在執行；可用 --port 指定其他埠號");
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

/// 啟動時重建索引，之後每小時清理過期登入與上傳檔。
async fn maintenance(app: AppState) {
    let _ = tokio::task::spawn_blocking(search::warm_up).await;
    events::prune_waiting(&app, util::now_ms()).await;
    match app.scan_library(false).await {
        Ok(n) => tracing::info!("曲庫共 {n} 首"),
        Err(e) => tracing::error!("掃描曲庫失敗：{e}"),
    }
    match library::complete_songs(&app).await {
        Ok(0) => {}
        Ok(n) => tracing::info!("補上 {n} 首歌的旋律輪廓"),
        Err(e) => tracing::error!("補上旋律輪廓失敗：{e}"),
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
        // 讀不到清單時不刪錄音。
        // 訪客離開後成績不再掛名，沒有人能刪除他的錄音，所以一起清掉。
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
        // 順序不能反：還原會先寫好備份，才把成績從資料庫拿掉。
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
