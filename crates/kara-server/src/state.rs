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

/// 整個伺服器共用的狀態。
pub struct App {
    pub cfg: ServerConfig,
    pub db: Db,
    settings: RwLock<Arc<AppSettings>>,
    /// 設定修改一次只處理一個，避免互相覆蓋。
    pub settings_lock: tokio::sync::Mutex<()>,
    /// 沒有匯入程式時，song.json 一次只改一份。
    pub package_lock: tokio::sync::Mutex<()>,
    /// 歌詞存檔一次一份：先比對版本再寫入。
    pub chart_lock: tokio::sync::Mutex<()>,
    pub rooms: Rooms,
    pub voices: Arc<crate::rooms::Voices>,
    pub services: Services,
    /// 把匯入交給運算主機的那一層，也就是 `services.imports`。
    pub remote: Arc<crate::compute::remote::Remote>,
    /// 替別台電腦處理時的狀態。
    pub share: crate::compute::share::Share,
    pub limiter: Limiter,
    setup_code: Mutex<Option<String>>,
    pub net: Net,
    /// 給外面的朋友用的邀請連結。
    pub tunnel: crate::tunnel::Tunnel,
    /// 匯入完成後要自動加入的房間。
    pub pending_enqueue: Arc<Mutex<Queued>>,
    /// 匯入工作用掉的上傳檔，歌曲完成後刪除。
    pub job_uploads: Mutex<HashMap<Id, Id>>,
    /// 檢查空間與登記新上傳要一次完成。
    pub upload_gate: Mutex<()>,
    /// 正在接收的錄音保留的空間。
    pub recordings: Mutex<HashMap<u64, crate::api::uploads::Held>>,
    /// 設定改過或網址可能變了，見 `events::info`。
    pub info: tokio::sync::Notify,
    /// 演唱中關閉麥克風功能時，這首歌（待唱項目）唱完才關。
    pub mic_held: Mutex<Option<Id>>,
    /// 輪播背景的檔案。
    pub background_files: crate::api::backgrounds::Store,
    pub skins: crate::skins::Store,
    pub sockets: crate::security::Sockets,
    /// 登出或改 PIN 時送出憑證雜湊，對應的 WebSocket 會立即斷線。
    pub revoked: tokio::sync::broadcast::Sender<String>,
    /// 歌單項目正在等的匯入工作，值是上次寫入的 (歌曲, 狀態)。
    pub list_jobs: Mutex<HashMap<Id, (Option<Id>, JobState)>>,
    pub uploading: Mutex<std::collections::HashSet<Id>>,
    pub exports: Mutex<HashMap<String, crate::api::archives::Ready>>,
    pub exporting: tokio::sync::Semaphore,
    /// 混音與加效果很吃處理器，同時只做幾份，唱歌的評分才不會被拖慢。
    pub rendering: tokio::sync::Semaphore,
    pub backups: crate::api::backup::State,
    pub shutdown: CancellationToken,
    pub tasks: TaskTracker,
}
pub type AppState = Arc<App>;
/// 匯入完成後要點的歌：哪個房間、誰點的、是否不受訪客的限制。
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Waiting {
    pub room: Id,
    /** 在舞台上點歌的人可能沒有登入 */
    pub by: Option<Profile>,
    pub trusted: bool,
    pub since: f64,
    /** 在待唱清單裡佔的位置。舊版存下來的沒有，完成時照一般規則加入 */
    #[serde(default)]
    pub item: Option<Id>,
    /** 點歌曲庫裡還沒下載的歌時才有 */
    #[serde(flatten)]
    pub wish: Wish,
}
/// 點歌時的選擇。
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
/// 以匯入工作編號查詢。好幾個人貼同一個連結時共用一個工作，每個人各有一筆。
pub type Queued = HashMap<Id, Vec<Waiting>>;
/// 存在資料庫裡，匯入到一半重新啟動時仍會自動點歌。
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
            shutdown: CancellationToken::new(),
            tasks: TaskTracker::new(),
        }
    }
    /// 其他裝置有沒有可能連到這台。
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
    /// 改過 `waiting` 之後呼叫。輪到寫入時才讀取內容，先後順序不會顛倒。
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
    /// 重新讀取曲庫資料夾，並讓各房間拿掉已經不在的歌。`moved` 是使用者換了資料夾。回傳歌曲數。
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
        // 上次關閉後才消失的歌，還留在存檔的清單裡。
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
    /// 存檔並立即套用。呼叫者需持有 `settings_lock` 並已檢查內容。
    pub async fn apply_settings(self: &Arc<Self>, new: AppSettings) -> ApiResult<()> {
        let old = self.settings();
        if *old == new {
            return Ok(());
        }
        if old.library_path != new.library_path {
            settings::check_library(&new.library_path)?;
        }
        // 先確定網路設定可行；新埠號被占用時整個修改不生效。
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
        // 單房間模式：線上房間全部關閉，裡面的人會收到通知。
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
            // 等這次回應送出後再換監聽埠。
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
    /// 本機房間正在唱的項目。
    fn singing(&self) -> Option<Id> {
        let r = self.rooms.local();
        let g = r.lock();
        g.room.current.as_ref().filter(|_| g.room.phase == RoomPhase::Singing).map(|i| i.id.clone())
    }
    /// 現在能不能用麥克風。功能關閉時，正在唱的歌還能用到唱完。
    pub fn mics_on(&self) -> bool {
        self.settings().features.microphone || self.held().is_some()
    }
    /// 手機現在能不能當麥克風。關閉時不再接受新的手機，正在唱的歌還能用到唱完。
    pub fn phone_mics_on(&self, connected: bool) -> bool {
        self.mics_on()
            && (self.settings().features.phone_mic || (connected && self.singing().is_some()))
    }
    async fn apply_audio(self: &Arc<Self>) {
        let mics = if self.mics_on() { self.settings().audio.mics.clone() } else { vec![] };
        self.rooms.local().lock().sync_mics(&mics);
        if self.native_active() {
            // 少一支麥克風不算設定失敗：其他部分照常套用，`GET /audio/status` 會列出找不到的裝置。
            if let Err(e) = self.services.audio.configure(&self.live_audio()).await {
                tracing::error!("audio settings: {e}");
            }
        } else {
            self.services.audio.close();
        }
        self.rooms.local().poke.notify_one();
    }
    /// 那首歌唱完了，關閉麥克風。開關裝置可能很久，不讓房間的時鐘等。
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
    /// 音訊設定，麥克風用房間目前的狀態（包含歌手自己的效果）。
    pub fn live_audio(&self) -> AudioSettings {
        let a = self.settings().audio.clone();
        AudioSettings {
            mics: self.rooms.local().lock().room.mics.clone(),
            monitor: a.monitoring(),
            ..a
        }
    }
    /// 只更新效果與音量，不重開裝置。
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
    /// 這台主機的 Rust 音訊引擎是否負責播放與收音。
    pub fn native_active(&self) -> bool {
        let s = self.settings();
        self.native_for(s.scenario, s.audio.engine)
    }
    /// 換成這樣設定時是不是由主機播放。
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
    /// 猜錯太多次就換一組。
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
        "\n  Setup code 首次設定碼：{code}\n  Enter it when you open the setup page on another device. 從其他裝置開啟網頁設定時需要輸入。\n"
    );
}
