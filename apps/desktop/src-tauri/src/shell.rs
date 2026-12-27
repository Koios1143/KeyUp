//! App state and lifecycle: start the server, hand over to the window, clean up.
use crate::{
    backend::{self, Running, StartOptions},
    firewall::{self, Firewall},
    paths::DataDir,
    prefs::{Prefs, ServerPeek},
    text, tray, windows,
};
use keepawake::KeepAwake;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use url::Url;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Boot {
    Starting,
    Ready,
    /// The folder chosen by the user is missing, e.g. the drive is not connected.
    DataMissing {
        path: PathBuf,
    },
    Failed {
        detail: String,
    },
}
#[derive(Default)]
pub struct Pending {
    pub files: Vec<PathBuf>,
    pub page: Option<String>,
}

pub struct Shell {
    pub args: crate::Args,
    pub data: DataDir,
    pub default_data: PathBuf,
    pub started: Instant,
    pub boot: Mutex<Boot>,
    pub origin: Mutex<Option<Url>>,
    pub pending: Mutex<Pending>,
    /// Which page each window is currently on, as reported by the UI.
    pub routes: Mutex<HashMap<String, String>>,
    pub quitting: AtomicBool,
    prefs: Mutex<Prefs>,
    /// The last time there was an import or singing.
    active: Mutex<Option<Instant>>,
    awake: Mutex<Option<KeepAwake>>,
    running: tokio::sync::Mutex<Option<Box<dyn Running>>>,
}
/// A thread failing while holding the lock should not bring the whole app to a halt.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shell {
    pub fn new(args: crate::Args, data: DataDir, default_data: PathBuf, started: Instant) -> Self {
        let prefs = if data.missing { Prefs::default() } else { Prefs::load(&data.path) };
        crate::text::choose(prefs.language.as_deref());
        Self {
            args,
            data,
            default_data,
            started,
            prefs: Mutex::new(prefs),
            boot: Mutex::new(Boot::Starting),
            origin: Mutex::default(),
            pending: Mutex::default(),
            routes: Mutex::default(),
            quitting: AtomicBool::new(false),
            active: Mutex::default(),
            awake: Mutex::default(),
            running: Default::default(),
        }
    }
    pub fn prefs(&self) -> Prefs {
        lock(&self.prefs).clone()
    }
    pub fn update(&self, f: impl FnOnce(&mut Prefs)) {
        let mut p = lock(&self.prefs);
        let before = p.clone();
        f(&mut p);
        if *p != before && !self.data.missing {
            p.save(&self.data.path);
        }
    }
    pub fn peek(&self) -> ServerPeek {
        ServerPeek::read(&self.data.path)
    }
    pub fn logs(&self) -> PathBuf {
        self.data.path.join("logs")
    }
}
pub fn get(app: &AppHandle) -> tauri::State<'_, Shell> {
    app.state::<Shell>()
}

/// Starts the server and takes the main window to it. On failure, stays on the startup screen and
/// explains why.
pub async fn boot(app: AppHandle) {
    let s = get(&app);
    if s.data.missing {
        *lock(&s.boot) = Boot::DataMissing { path: s.data.path.clone() };
        windows::show_main(&app);
        return;
    }
    *lock(&s.boot) = Boot::Starting;
    let peek = s.peek();
    explain_firewall(&app, &peek).await;
    let port = s.args.port.or_else(|| match backend::usable_port(peek.port) {
        0 => {
            tracing::warn!("port {} is in use; choosing another", peek.port);
            Some(0)
        }
        _ => None,
    });
    let options = StartOptions { data: s.data.path.clone(), port, demo: s.args.demo };
    let started = async { backend::select()?.start(options).await }.await;
    let origin = match started {
        Ok(r) => {
            let o = r.origin();
            *s.running.lock().await = Some(r);
            o
        }
        Err(e) => {
            fail(&app, format!("{e:#}"));
            return;
        }
    };
    let Some(origin) = origin else {
        fail(&app, "server reported no address".into());
        return;
    };
    tracing::info!("server ready at {origin} after {} ms", s.started.elapsed().as_millis());
    *lock(&s.boot) = Boot::Ready;
    windows::attach(&app, origin);
    let opened_by_system = s.args.autostart;
    if peek.setup_done && s.prefs().stage_on_start {
        windows::open_stage(&app);
    } else if !opened_by_system {
        windows::show_main(&app);
    }
    tray::refresh(&app);
    tauri::async_runtime::spawn(crate::update::watch(app.clone()));
    watch(app.clone()).await;
}
fn fail(app: &AppHandle, detail: String) {
    tracing::error!("server did not start: {detail}");
    *lock(&get(app).boot) = Boot::Failed { detail };
    windows::show_main(app);
}

/// Importing, syncing or singing right now.
pub async fn busy(app: &AppHandle) -> bool {
    match get(app).running.lock().await.as_ref() {
        Some(r) => r.busy().await,
        None => false,
    }
}

/// Adjusts when the port or the displays change.
async fn watch(app: AppHandle) {
    let mut displays = windows::displays(&app);
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let s = get(&app);
        if s.quitting.load(Ordering::Relaxed) {
            return;
        }
        // There is no address at the moment the network settings are reapplied; wait for the next
        // round.
        let now = s.running.lock().await.as_ref().and_then(|r| r.origin());
        if let Some(o) = now
            && lock(&s.origin).as_ref() != Some(&o)
        {
            tracing::info!("address changed to {o}");
            windows::attach(&app, o);
        }
        let d = windows::displays(&app);
        if d != displays {
            displays = d;
            windows::sync_flags(&app);
            tray::refresh(&app);
        }
        if busy(&app).await {
            *lock(&s.active) = Some(Instant::now());
        }
        sync_awake(&app);
    }
}

/// Windows shows a firewall prompt when the app is opened to the local network. Explain first; the
/// choice is the user's.
async fn explain_firewall(app: &AppHandle, peek: &ServerPeek) {
    let s = get(app);
    if !peek.lan
        || s.args.autostart
        || s.args.port == Some(0)
        || s.prefs().firewall_explained
        || firewall::status() != Firewall::Undecided
    {
        return;
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .message(text::firewall_body())
        .title(text::firewall_title())
        .kind(MessageDialogKind::Info)
        .buttons(MessageDialogButtons::OkCustom(text::proceed().into()))
        .show(move |_| {
            let _ = tx.send(());
        });
    let _ = rx.await;
    s.update(|p| p.firewall_explained = true);
}

/// Do not fall asleep right away between two songs; also leave some time after an import finishes.
const LINGER: Duration = Duration::from_secs(5 * 60);
fn want_awake(on: bool, active: Option<Duration>) -> bool {
    on && active.is_some_and(|d| d < LINGER)
}

/// Keeps the computer from sleeping while importing or singing. When the screen turns off still
/// follows the system settings; during stage playback the page itself asks the system to keep it
/// on. The Windows state is tied to the thread, so it is always set on the main thread.
pub fn sync_awake(app: &AppHandle) {
    let wanted = |s: &Shell| want_awake(s.prefs().keep_awake, lock(&s.active).map(|t| t.elapsed()));
    let s = get(app);
    if wanted(&s) == lock(&s.awake).is_some() {
        return;
    }
    let a = app.clone();
    let _ = app.run_on_main_thread(move || {
        let s = get(&a);
        let want = wanted(&s);
        let mut slot = lock(&s.awake);
        if want == slot.is_some() {
            return;
        }
        *slot = if want {
            keepawake::Builder::default()
                .display(false)
                .idle(true)
                .reason(text::awake_reason())
                .app_name(kara_core::PRODUCT_NAME)
                .app_reverse_domain("dev.karaoke.desktop")
                .create()
                .inspect_err(|e| tracing::warn!("keep awake: {e}"))
                .ok()
        } else {
            None
        };
        tracing::info!("keep the computer awake: {}", slot.is_some());
    });
}

/// Shuts down the server before exiting. Runs only once.
pub fn quit(app: &AppHandle) {
    finish(app, false)
}
pub fn restart(app: &AppHandle) {
    finish(app, true)
}
fn finish(app: &AppHandle, again: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if close(&app).await {
            if again { app.request_restart() } else { app.exit(0) }
        }
    });
}
/// Hides the windows and shuts down the server. Returns false if already shutting down.
pub async fn close(app: &AppHandle) -> bool {
    let s = get(app);
    if s.quitting.swap(true, Ordering::SeqCst) {
        return false;
    }
    windows::remember(app);
    for w in app.webview_windows().values() {
        let _ = w.hide();
    }
    let r = s.running.lock().await.take();
    if let Some(r) = r
        && tokio::time::timeout(Duration::from_secs(12), r.shutdown()).await.is_err()
    {
        tracing::warn!("server did not stop in time");
    }
    tracing::info!("bye");
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stays_awake_only_around_activity() {
        assert!(!want_awake(true, None), "an open but idle app lets the computer sleep");
        assert!(want_awake(true, Some(Duration::ZERO)));
        assert!(want_awake(true, Some(Duration::from_secs(299))));
        assert!(!want_awake(true, Some(LINGER)));
        assert!(!want_awake(false, Some(Duration::ZERO)));
    }
}
