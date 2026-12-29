//! The connected music servers (Jellyfin, Subsonic, Plex). They are kept in one file in the data
//! folder that only this user can read. It amounts to sign-ins, so its content is never returned,
//! logged or included in backups; talking to the servers happens in `kara_media::sources::servers`.
use crate::{
    error::{ApiResult, AppError},
    state::App,
    tls::write_private,
    util::{new_id, now_ms},
};
use kara_core::*;
use kara_media::sources::{
    Connector, ServerBook, StoredServer,
    servers::{Address, PlexAccount},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Instant,
};

const MAX_SERVERS: usize = 20;
const MAX_PINS: usize = 20;

#[derive(Default)]
pub struct State {
    /// The file is changed by one request at a time.
    changing: tokio::sync::Mutex<()>,
    pins: Mutex<HashMap<Id, Pin>>,
}
/// A sign-in at plex.tv that is under way. The account's tokens stay here and are never sent to
/// the browser.
#[derive(Clone)]
struct Pin {
    code: u64,
    until: Instant,
    account: Option<Arc<PlexAccount>>,
}

fn file(data: &Path) -> PathBuf {
    data.join(kara_pipeline::MUSIC_SERVERS)
}
pub fn load(data: &Path) -> ServerBook {
    ServerBook::load(&file(data))
}
pub fn save(data: &Path, book: &ServerBook) -> ApiResult<()> {
    Ok(write_private(&file(data), &serde_json::to_vec_pretty(book)?)?)
}
/// The server that a `library://` address belongs to. Everybody who may import may use it: the
/// owner connected it for that.
pub fn of(data: &Path, url: &str) -> ApiResult<StoredServer> {
    let a = Address::parse(url).map_err(|e| AppError(e.into()))?;
    load(data).get(&a.server).cloned().ok_or_else(gone)
}
fn gone() -> AppError {
    AppError::new(ErrorCode::MusicServerGone, "this music server is not connected")
}

fn connector(app: &App, device: &str) -> ApiResult<Connector> {
    let proxy = app.settings().import.proxy.clone().filter(|p| !p.trim().is_empty());
    let c = Connector::new(device, proxy.as_deref()).map_err(failed)?;
    match &app.cfg.plex_tv {
        Some(u) => c.plex_tv(u).map_err(failed),
        None => Ok(c),
    }
}
fn failed(e: kara_media::MediaError) -> AppError {
    AppError(e.into())
}

pub fn list(app: &App, owner: bool) -> Vec<MusicServer> {
    load(&app.cfg.data_dir).servers.iter().map(|s| s.public(owner)).collect()
}

/// Connects and remembers a server. Adding one again replaces its sign-in.
pub async fn connect(app: &App, want: ConnectMusicServer) -> ApiResult<MusicServer> {
    let state = &app.music_servers;
    let _one = state.changing.lock().await;
    let mut book = load(&app.cfg.data_dir);
    let c = connector(app, &book.device)?;
    let new = match (&want.pin, &want.machine) {
        (Some(pin), Some(machine)) if want.kind == MusicServerKind::Plex => {
            let account =
                state.pin(pin)?.account.ok_or_else(|| AppError::invalid("not signed in yet"))?;
            c.connect_plex(&account, machine).await.map_err(failed)?
        }
        _ => c.connect(&want).await.map_err(failed)?,
    };
    let old = book.get(&new.id).cloned();
    if old.is_none() && book.servers.len() >= MAX_SERVERS {
        return Err(AppError::invalid(format!("at most {MAX_SERVERS} music servers")));
    }
    let shown = new.public(true);
    book.put(new.clone());
    save(&app.cfg.data_dir, &book)?;
    // The session of the former sign-in is of no more use, unless it is the same one.
    if let Some(old) = old.filter(|o| o.credential != new.credential) {
        c.sign_out(&old).await;
    }
    if let Some(p) = &want.pin {
        state.pins().remove(p);
    }
    Ok(shown)
}

pub async fn check(app: &App, id: &str) -> ApiResult<()> {
    let book = load(&app.cfg.data_dir);
    let s = book.get(id).ok_or_else(gone)?;
    connector(app, &book.device)?.check(s).await.map(drop).map_err(failed)
}

pub async fn remove(app: &App, id: &str) -> ApiResult<()> {
    let _one = app.music_servers.changing.lock().await;
    let mut book = load(&app.cfg.data_dir);
    let Some(i) = book.servers.iter().position(|s| s.id == id) else { return Ok(()) };
    let old = book.servers.remove(i);
    save(&app.cfg.data_dir, &book)?;
    connector(app, &book.device)?.sign_out(&old).await;
    Ok(())
}

pub async fn plex_start(app: &App) -> ApiResult<PlexPin> {
    let _one = app.music_servers.changing.lock().await;
    let book = load(&app.cfg.data_dir);
    // The code belongs to this device id, so the id has to be there next time.
    save(&app.cfg.data_dir, &book)?;
    let c = connector(app, &book.device)?.plex_code().await.map_err(failed)?;
    let id = new_id();
    let mut pins = app.music_servers.pins();
    pins.retain(|_, p| p.until > Instant::now());
    if pins.len() >= MAX_PINS {
        return Err(AppError::new(ErrorCode::RateLimited, "too many sign-ins at once"));
    }
    pins.insert(id.clone(), Pin { code: c.id, until: Instant::now() + c.valid, account: None });
    Ok(PlexPin { id, code: c.code, expires_at: now_ms() + c.valid.as_millis() as f64 })
}
pub async fn plex_poll(app: &App, id: &str) -> ApiResult<PlexSignIn> {
    let state = &app.music_servers;
    let mut pin = state.pin(id)?;
    if pin.account.is_none() {
        let book = load(&app.cfg.data_dir);
        let a = connector(app, &book.device)?.plex_account(pin.code).await.map_err(failed)?;
        pin.account = a.map(Arc::new);
        if let Some(p) = state.pins().get_mut(id) {
            p.account.clone_from(&pin.account);
        }
    }
    Ok(PlexSignIn { machines: pin.account.map(|a| a.machines()) })
}

impl State {
    fn pins(&self) -> std::sync::MutexGuard<'_, HashMap<Id, Pin>> {
        self.pins.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn pin(&self, id: &str) -> ApiResult<Pin> {
        self.pins()
            .get(id)
            .filter(|p| p.until > Instant::now())
            .cloned()
            .ok_or_else(|| AppError::not_found("sign-in"))
    }
}
