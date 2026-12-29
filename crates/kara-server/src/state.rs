use crate::{
    config::ServerConfig,
    db::Db,
    error::{ApiResult, AppError},
    net::Net,
    rooms::Rooms,
    security::Limiter,
    services::Services,
    settings,
    util::random_below,
};
use kara_core::*;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

/// State shared by the whole server.
pub struct App {
    pub cfg: ServerConfig,
    pub db: Db,
    settings: RwLock<Arc<AppSettings>>,
    /// Settings changes are processed one at a time, so they do not overwrite each other.
    pub settings_lock: tokio::sync::Mutex<()>,
    /// Without an importer, only one song.json is changed at a time.
    pub package_lock: tokio::sync::Mutex<()>,
    /// Lyrics are saved one at a time: compare versions, then write.
    pub chart_lock: tokio::sync::Mutex<()>,
    pub rooms: Rooms,
    pub voices: Arc<crate::rooms::Voices>,
    pub services: Services,
    /// The layer that hands imports to a compute host, which is `services.imports`.
    pub remote: Arc<crate::compute::remote::Remote>,
    /// State while processing for another computer.
    pub share: crate::compute::share::Share,
    pub limiter: Limiter,
    setup_code: Mutex<Option<String>>,
    pub net: Net,
    /// Invitation links for friends outside.
    pub tunnel: crate::tunnel::Tunnel,
    /// The rooms to add to automatically once an import finishes.
    pub pending_enqueue: Arc<Mutex<Queued>>,
    /// Uploaded files used by import jobs, deleted once the song is done.
    pub job_uploads: Mutex<HashMap<Id, Id>>,
    /// Checking space and registering a new upload must happen as one step.
    pub upload_gate: Mutex<()>,
    /// Space reserved for recordings being received.
    pub recordings: Mutex<HashMap<u64, crate::api::uploads::Held>>,
    /// Settings changed or the URL may have changed, see `events::info`.
    pub info: tokio::sync::Notify,
    /// When the microphone feature is turned off during singing, it turns off only after this song
    /// (queue item) ends.
    pub mic_held: Mutex<Option<Id>>,
    /// Slideshow background files.
    pub background_files: crate::api::backgrounds::Store,
    pub skins: crate::skins::Store,
    pub sockets: crate::security::Sockets,
    /// Token hashes are sent on sign-out or PIN change, and the matching WebSockets disconnect
    /// immediately.
    pub revoked: tokio::sync::broadcast::Sender<String>,
    /// Import jobs that playlist items are waiting on; the value is the (song, state) last written.
    pub list_jobs: Mutex<HashMap<Id, (Option<Id>, JobState)>>,
    pub uploading: Mutex<std::collections::HashSet<Id>>,
    pub exports: Mutex<HashMap<String, crate::api::archives::Ready>>,
    pub exporting: tokio::sync::Semaphore,
    /// Mixing and adding effects are CPU-heavy, so only a few run at once to keep scoring during
    /// singing from slowing down.
    pub rendering: tokio::sync::Semaphore,
    pub backups: crate::api::backup::State,
    pub music_servers: crate::music_servers::State,
    pub shutdown: CancellationToken,
    pub tasks: TaskTracker,
}
pub type AppState = Arc<App>;
/// A song to add once its import finishes: which room, who requested it and whether guest
/// restrictions are waived.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Waiting {
    pub room: Id,
    /** Someone requesting on the stage may not be signed in */
    pub by: Option<Profile>,
    pub trusted: bool,
    pub since: f64,
    /**
     * The place held in the queue. Entries saved by old versions have none and are added by the
     * normal rules when done
     */
    #[serde(default)]
    pub item: Option<Id>,
    /** Present only when requesting a library song not yet downloaded */
    #[serde(flatten)]
    pub wish: Wish,
}
/// The choices made at request time.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Wish {
    pub key: Option<i8>,
    pub next: bool,
    pub singers: Vec<SingerSlot>,
    pub relay: Option<Relay>,
    pub record: Option<bool>,
    pub reactions: Option<bool>,
    pub keep: bool,
}
impl Waiting {
    pub fn who(&self) -> Option<&Id> {
        self.by.as_ref().map(|p| &p.id)
    }
}
/// Looked up by import job id. When several people paste the same link they share one job, with an
/// entry for each.
pub type Queued = HashMap<Id, Vec<Waiting>>;
/// Stored in the database, so songs are still added automatically after a restart midway through an
/// import.
const WAITING: &str = "pending_enqueue";

impl App {
    pub fn new(
        cfg: ServerConfig,
        db: Db,
        settings: AppSettings,
        rooms: Rooms,
        voices: crate::rooms::Voices,
        services: Services,
        remote: Arc<crate::compute::remote::Remote>,
    ) -> Self {
        let setup_code = (!settings.setup_done).then(new_setup_code);
        let queued: Queued = db
            .read_sync(|c| crate::db::meta_get(c, WAITING))
            .unwrap_or_default()
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default();
        Self {
            net: Net::new(&cfg),
            tunnel: Default::default(),
            info: Default::default(),
            mic_held: Default::default(),
            background_files: crate::api::backgrounds::Store::open(&cfg.data_dir),
            skins: crate::skins::Store::open(&cfg.data_dir),
            cfg,
            db,
            settings: RwLock::new(Arc::new(settings)),
            settings_lock: Default::default(),
            package_lock: Default::default(),
            chart_lock: Default::default(),
            rooms,
            voices: Arc::new(voices),
            services,
            remote,
            share: Default::default(),
            limiter: Limiter::default(),
            setup_code: Mutex::new(setup_code),
            pending_enqueue: Arc::new(Mutex::new(queued)),
            job_uploads: Mutex::default(),
            upload_gate: Mutex::default(),
            recordings: Mutex::default(),
            sockets: Default::default(),
            revoked: tokio::sync::broadcast::channel(64).0,
            list_jobs: Mutex::default(),
            uploading: Mutex::default(),
            exports: Mutex::default(),
            exporting: tokio::sync::Semaphore::new(1),
            rendering: tokio::sync::Semaphore::new(2),
            backups: Default::default(),
            music_servers: Default::default(),
            shutdown: CancellationToken::new(),
            tasks: TaskTracker::new(),
        }
    }
    /// Whether other devices could possibly reach this computer.
    pub fn reachable(&self, n: &NetworkSettings) -> bool {
        n.lan
            || n.public_url.is_some()
            || self.tunnel.active()
            || n.https == HttpsMode::Tailscale
            || self.cfg.bind.is_some_and(|b| !b.is_loopback())
            || !self.cfg.trust_local
            || !self.cfg.trusted_proxies.is_empty()
    }
    pub fn waiting(&self) -> std::sync::MutexGuard<'_, Queued> {
        self.pending_enqueue.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Call after changing `waiting`. The content is read only when its turn to write comes, so the
    /// order is never reversed.
    pub async fn save_waiting(&self) {
        let q = self.pending_enqueue.clone();
        let r = self
            .db
            .write(move |c| {
                let j = serde_json::to_string(&*q.lock().unwrap_or_else(|e| e.into_inner()))?;
                crate::db::meta_set(c, WAITING, &j)
            })
            .await;
        if let Err(e) = r {
            tracing::error!("save waiting songs: {e}");
        }
    }
    /// Reread the library folder and have each room remove songs that are gone. `moved` means the
    /// user changed folders. Returns the number of songs.
    pub async fn scan_library(self: &Arc<Self>, moved: bool) -> ApiResult<usize> {
        let found = crate::library::scan(&self.db, &self.library(), moved).await?;
        let queued: std::collections::HashSet<Id> = self
            .rooms
            .all()
            .iter()
            .flat_map(|r| {
                let g = r.lock();
                g.room
                    .queue
                    .iter()
                    .chain(&g.room.current)
                    .filter(|i| i.job_id.is_none())
                    .map(|i| i.song.id.clone())
                    .collect::<Vec<_>>()
            })
            .collect();
        // Songs that disappeared after the last shutdown are still in the saved queue.
        let mut gone = self
            .db
            .read(move |c| {
                let mut gone = std::collections::HashSet::new();
                for i in queued {
                    if crate::library::get(c, &i)?.is_none() {
                        gone.insert(i);
                    }
                }
                Ok(gone)
            })
            .await?;
        gone.extend(found.removed);
        for id in &gone {
            self.song_removed(id);
        }
        Ok(found.songs)
    }
    pub fn settings(&self) -> Arc<AppSettings> {
        self.settings.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// Save and apply immediately. The caller must hold `settings_lock` and have checked the
    /// content.
    pub async fn apply_settings(self: &Arc<Self>, new: AppSettings) -> ApiResult<()> {
        let old = self.settings();
        if *old == new {
            return Ok(());
        }
        if old.library_path != new.library_path {
            settings::check_library(&new.library_path)?;
        }
        // Make sure the network settings work first; if a new port is taken, none of the change
        // takes effect.
        if old.network != new.network {
            self.net.reserve(&old.network, &new.network).map_err(AppError::from)?;
        }
        settings::save(&self.cfg, &new)?;
        *self.settings.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(new.clone());
        if new.setup_done {
            *self.setup_code.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        if old.library_path != new.library_path
            && let Err(e) = self.scan_library(true).await
        {
            tracing::error!("scan library: {e}");
        }
        self.services.imports.settings_changed(&new);
        let mic = old.features.microphone != new.features.microphone;
        if mic {
            *self.held() = if new.features.microphone { None } else { self.singing() };
        }
        let wait = self.held().is_some();
        if old.audio != new.audio || (mic && !wait) || old.scenario != new.scenario {
            self.apply_audio().await;
        }
        if old.features.public_api && !new.features.public_api {
            for r in self.rooms.all() {
                r.lock().close_api();
            }
        }
        // Single-room mode: all online rooms close, and the people in them are notified.
        if old.features.online_rooms && !new.features.online_rooms {
            for r in self.rooms.all() {
                if !r.is_local
                    && let Err(e) = self.close_room(&r).await
                {
                    tracing::warn!("close room: {e}");
                }
            }
        }
        if old.party != new.party
            || (old.audio.feedback_guard, old.audio.mic_wiring)
                != (new.audio.feedback_guard, new.audio.mic_wiring)
        {
            self.sync_rooms();
        }
        if old.backgrounds != new.backgrounds {
            self.backgrounds_changed();
        }
        if old.skin != new.skin {
            self.skins_changed();
        }
        if old.network != new.network || old.setup_done != new.setup_done {
            let app = self.clone();
            // Change the listening port only after this response has been sent.
            self.spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                crate::net::reapply(&app).await;
                app.info.notify_one();
            });
        }
        self.info.notify_one();
        Ok(())
    }
    fn held(&self) -> std::sync::MutexGuard<'_, Option<Id>> {
        self.mic_held.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// The item being sung in the local room.
    fn singing(&self) -> Option<Id> {
        let r = self.rooms.local();
        let g = r.lock();
        g.room.current.as_ref().filter(|_| g.room.phase == RoomPhase::Singing).map(|i| i.id.clone())
    }
    /// Whether microphones can be used now. When the feature is off, the song being sung can still
    /// use them until it ends.
    pub fn mics_on(&self) -> bool {
        self.settings().features.microphone || self.held().is_some()
    }
    /// Whether a phone can be used as a microphone now. When off, new phones are not accepted, and
    /// the song being sung can still use them until it ends.
    pub fn phone_mics_on(&self, connected: bool) -> bool {
        self.mics_on()
            && (self.settings().features.phone_mic || (connected && self.singing().is_some()))
    }
    async fn apply_audio(self: &Arc<Self>) {
        let mics = if self.mics_on() { self.settings().audio.mics.clone() } else { vec![] };
        self.rooms.local().lock().sync_mics(&mics);
        if self.native_active() {
            // One missing microphone does not make the settings fail: the rest apply as usual, and
            // `GET /audio/status` lists the devices not found.
            if let Err(e) = self.services.audio.configure(&self.live_audio()).await {
                tracing::error!("audio settings: {e}");
            }
        } else {
            self.services.audio.close();
        }
        self.rooms.local().poke.notify_one();
    }
    /// That song has ended; turn the microphones off. Opening and closing devices can take a long
    /// time, so the room clock does not wait for it.
    pub fn release_mics(self: &Arc<Self>) {
        let now = self.held().is_some().then(|| self.singing());
        if now.is_none_or(|n| {
            let mut h = self.held();
            if *h == n {
                return true;
            }
            *h = None;
            false
        }) {
            return;
        }
        let app = self.clone();
        self.spawn(async move {
            let _g = app.settings_lock.lock().await;
            app.save_mics();
            app.apply_audio().await;
        });
    }
    /// Audio settings, with microphones in the room's current state (including singers' own
    /// effects).
    pub fn live_audio(&self) -> AudioSettings {
        let a = self.settings().audio.clone();
        AudioSettings {
            mics: self.rooms.local().lock().room.mics.clone(),
            monitor: a.monitoring(),
            ..a
        }
    }
    /// Only update effects and volume, without reopening the devices.
    pub fn store_mics(&self, list: &[MicConfig]) {
        let mut s = (*self.settings()).clone();
        for m in &mut s.audio.mics {
            if let Some(x) = list.iter().find(|x| x.id == m.id) {
                (m.fx, m.gain_db) = (x.fx.clone(), x.gain_db);
            }
        }
        if let Err(e) = settings::save(&self.cfg, &s) {
            tracing::error!("save microphones: {}", e.0.message);
            return;
        }
        *self.settings.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(s);
    }
    pub fn library(&self) -> PathBuf {
        PathBuf::from(&self.settings().library_path)
    }
    /// Whether this host's Rust audio engine handles playback and capture.
    pub fn native_active(&self) -> bool {
        let s = self.settings();
        self.native_for(s.scenario, s.audio.engine)
    }
    /// Whether the host would play the audio with these settings.
    pub fn native_for(&self, scenario: Scenario, engine: AudioEngine) -> bool {
        let want = match engine {
            AudioEngine::Native => true,
            AudioEngine::Browser => false,
            AudioEngine::Auto => scenario.speakers() || self.cfg.embedded,
        };
        want && self.services.audio.available()
    }
    pub fn setup_code(&self) -> Option<String> {
        self.setup_code.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// Replace the code after too many wrong guesses.
    pub fn rotate_setup_code(&self) {
        let mut c = self.setup_code.lock().unwrap_or_else(|e| e.into_inner());
        if c.is_some() {
            let n = new_setup_code();
            print_setup_code(&n);
            *c = Some(n);
        }
    }
    pub fn spawn(&self, f: impl Future<Output = ()> + Send + 'static) {
        self.tasks.spawn(f);
    }
}
fn new_setup_code() -> String {
    (0..8)
        .map(|_| char::from(b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ"[random_below(31) as usize]))
        .collect()
}
pub fn print_setup_code(code: &str) {
    println!(
        "\n  Setup code: {code}\n  Enter it when you open the setup page on another device.\n"
    );
}
