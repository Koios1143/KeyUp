//! 現場的那一側：包在匯入程式外面。需要模型的匯入交給運算主機，完成後把 `.kara` 抓回來放進本機曲庫。
//!
//! 對伺服器其他部分來說它就是匯入程式。同一個工作從頭到尾只有一個編號，
//! 中途改成簡易模式或改在本機處理時也不變，待唱清單與歌單的登記才不會失效。
use super::{
    client::{self, Host, temporary},
    pool::Pool,
};
use crate::{
    db::Db,
    error::ApiResult,
    library,
    services::*,
    util::{new_id, now_ms},
};
use async_trait::async_trait;
use kara_core::*;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, RwLock, Weak},
    time::{Duration, Instant},
};
use tokio::sync::{Notify, Semaphore, broadcast};
use tokio_util::sync::CancellationToken;

const KEEP_FINISHED_MS: f64 = 7.0 * 86_400_000.0;
/// 進度條裡，遠端處理佔的比例；剩下的是把歌抓回來。
pub(super) const WORK: f32 = 0.85;

/// 存進資料庫的內容，重新啟動後接著做。
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Rec {
    pub(super) job: ImportJob,
    pub(super) req: ImportRequest,
    by: Option<Id>,
    /// 交給哪一台；空白是還沒分配。
    pub(super) host_url: String,
    /// 每次重新送出都換一個。對方以它判斷是不是同一次請求。
    pub(super) key: String,
    /// 送出過，但不一定收到回應。
    #[serde(default)]
    pub(super) sent: bool,
    pub(super) upload_id: Option<Id>,
    pub(super) remote_id: Option<Id>,
    /// 已改由本機的匯入程式處理。
    pub(super) inner_id: Option<Id>,
    /// 之前接手過的本機工作，不要另外列出來。
    #[serde(default)]
    past: Vec<Id>,
    /// 重新下載時取代原本的歌。
    #[serde(default)]
    replace: bool,
    /// 使用者核對後的內容。
    #[serde(default)]
    pub(super) answer: Option<Answer>,
    /// 點歌的人在下載時就確認過歌名，之後只問還有疑點的部分。
    #[serde(default)]
    named: bool,
    /// 替別台電腦轉交的工作：核對的內容原樣轉給那台。
    #[serde(default)]
    client: bool,
    /// 這首新歌已經過的主機。
    #[serde(default)]
    via: Vec<Id>,
    /// 對方曲庫裡的編號。
    #[serde(default)]
    pub(super) remote_song: Option<Id>,
}
/// `sent`：運算主機已經收到。歌名與歌手一定有值，不受對方之後的結果影響。
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Answer {
    title: String,
    artist: String,
    #[serde(default)]
    more: ConfirmRequest,
    #[serde(default)]
    pub(super) sent: bool,
}
impl Answer {
    fn request(&self) -> ConfirmRequest {
        ConfirmRequest {
            title: Some(self.title.clone()),
            artist: Some(self.artist.clone()),
            ..self.more.clone()
        }
    }
}
/// 內容來自另一台電腦：限制長度，並拿掉只在那台有意義的欄位。
fn received(mut r: SongReview) -> SongReview {
    let short = |s: &mut String, n: usize| {
        if s.chars().count() > n {
            *s = s.chars().take(n).collect()
        }
    };
    let candidate = |c: &mut LyricCandidate| {
        short(&mut c.title, 300);
        short(&mut c.artist, 300);
        short(&mut c.preview, 1000);
    };
    r.others.truncate(30);
    r.guesses.truncate(10);
    r.others.iter_mut().for_each(candidate);
    for g in &mut r.guesses {
        short(&mut g.title, 300);
        short(&mut g.artist, 300);
    }
    if let Some(l) = &mut r.lyrics {
        short(&mut l.title, 300);
        short(&mut l.artist, 300);
        short(&mut l.preview, 1000);
    }
    for s in [&mut r.title, &mut r.artist, &mut r.query] {
        short(s, 300);
    }
    r.original = None;
    r
}
fn again(r: &SongReview) -> bool {
    r.doubts.contains(&Doubt::ChangedAfterConfirm)
}
impl Rec {
    /// 沒有做完，也沒有歌可以核對。再試一次時會重新詢問。
    fn no_song(&mut self) {
        if self.job.song_id.is_none() {
            self.job.review = None;
        }
    }
    /// 本機換了一個工作來做同一首歌。
    fn switch(&mut self, new: &str) {
        if self.inner_id.as_deref() != Some(new) {
            self.past.extend(self.inner_id.replace(new.into()));
        }
    }
}
#[derive(Clone)]
pub(super) struct Work {
    pub(super) rec: Rec,
    pub(super) poke: Arc<Notify>,
    pub(super) cancel: CancellationToken,
    /** 最後一次收到對方的資料 */
    heard: Instant,
}

impl Work {
    /** 從歌曲庫下載，不是處理新歌 */
    fn fetches(&self) -> bool {
        matches!(self.rec.req.source, ImportSource::Library { .. })
    }
}

pub struct Remote {
    me: Weak<Self>,
    pub(super) inner: Arc<dyn ImportService>,
    pub(super) archives: Arc<dyn Archives>,
    models: Arc<dyn ModelService>,
    pub(super) db: Db,
    pub(super) dir: PathBuf,
    settings: RwLock<AppSettings>,
    work: Mutex<HashMap<Id, Work>>,
    pub(super) events: broadcast::Sender<ImportEvent>,
    pub(super) pool: Arc<Pool>,
    /// 同時抓回幾首做好的歌。
    saving: Semaphore,
    /// 改交給本機時，先登記好對應關係才轉送事件。
    handover: tokio::sync::RwLock<()>,
    capable: Mutex<Option<(Instant, bool)>>,
    pub(super) stop: CancellationToken,
    pub sync: super::sync::Sync,
    pub library: super::library::Library,
    /// 從歌曲庫下載的歌不必等處理中的工作。
    fetches: Semaphore,
    /// 連不上運算主機這麼多毫秒就換一台做；沒有別台時，替房間點的歌改在這台處理。
    pub alone_ms: std::sync::atomic::AtomicU64,
    /// 哪些歌正在唱。
    singing: RwLock<Option<OnAir>>,
    /// 哪些歌排在清單上，或剛唱完。
    pub(super) in_rooms: std::sync::OnceLock<OnAir>,
}
type OnAir = Arc<dyn Fn(&str) -> bool + Send + Sync>;
fn offline(m: &str) -> ApiError {
    ApiError::new(ErrorCode::Offline, m)
}
fn plain(e: crate::error::AppError) -> ApiError {
    e.0
}

impl Remote {
    pub fn new(
        services: &Services,
        db: Db,
        data: &std::path::Path,
        settings: &AppSettings,
    ) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            inner: services.imports.clone(),
            archives: services.archives.clone(),
            models: services.models.clone(),
            db,
            dir: data.join("compute"),
            settings: RwLock::new(settings.clone()),
            work: Mutex::default(),
            events: broadcast::channel(1024).0,
            pool: Default::default(),
            saving: Semaphore::new(4),
            handover: Default::default(),
            capable: Mutex::default(),
            stop: CancellationToken::new(),
            sync: Default::default(),
            library: Default::default(),
            fetches: Semaphore::new(2),
            alone_ms: 45_000.into(),
            singing: Default::default(),
            in_rooms: Default::default(),
        })
    }
    pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Id, Work>> {
        self.work.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(super) fn arc(&self) -> Option<Arc<Self>> {
        self.me.upgrade()
    }
    pub(super) fn settings(&self) -> std::sync::RwLockReadGuard<'_, AppSettings> {
        self.settings.read().unwrap_or_else(|e| e.into_inner())
    }
    pub(super) fn on_air(&self, song: &str) -> bool {
        self.singing.read().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|f| f(song))
    }
    /// 這首歌若由歌曲庫那台處理，它在那台的編號。
    pub(super) fn made_there(&self, song: &str) -> Option<Id> {
        let url = self.library_host()?.url;
        self.lock()
            .values()
            .find(|w| w.rec.job.song_id.as_deref() == Some(song) && w.rec.host_url == url)
            .and_then(|w| w.rec.remote_song.clone())
    }
    /// 對方正在替這台處理的歌。
    pub(super) fn expected(&self) -> Vec<Id> {
        self.lock()
            .values()
            .filter(|w| active(&w.rec.job))
            .filter_map(|w| w.rec.remote_song.clone())
            .collect()
    }
    /// 哪些歌還會用到，不能清理。
    pub fn watch_rooms(&self, f: OnAir) {
        let _ = self.in_rooms.set(f);
    }
    pub(super) fn library(&self) -> PathBuf {
        PathBuf::from(&self.settings.read().unwrap_or_else(|e| e.into_inner()).library_path)
    }
    /// 轉送本機匯入程式的事件，並接續上次沒做完的工作。
    pub async fn start(&self) {
        let Some(me) = self.arc() else { return };
        let mut rx = self.inner.subscribe();
        let m = me.clone();
        tokio::spawn(async move {
            loop {
                let e = tokio::select! { _ = m.stop.cancelled() => return, e = rx.recv() => e };
                match e {
                    Ok(e) => m.forward(e).await,
                    Err(broadcast::error::RecvError::Lagged(_)) => m.catch_up().await,
                    Err(_) => return,
                }
            }
        });
        let recs = self
            .db
            .read(|c| {
                Ok(c.prepare("SELECT json FROM compute_work")?
                    .query_map([], |r| r.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?)
            })
            .await
            .unwrap_or_default();
        for r in recs.iter().filter_map(|j| serde_json::from_str::<Rec>(j).ok()) {
            let (id, run) = (r.job.id.clone(), active(&r.job) && r.inner_id.is_none());
            self.lock().insert(
                id.clone(),
                Work {
                    rec: r,
                    poke: Default::default(),
                    cancel: self.stop.child_token(),
                    heard: Instant::now(),
                },
            );
            if run {
                self.spawn(id);
            }
        }
        self.catch_up().await;
        self.resume_sync().await;
        tokio::spawn(me.follow_library());
    }
    async fn forward(&self, e: ImportEvent) {
        let _order = self.handover.read().await;
        let ImportEvent::Job(j) = e else {
            let _ = self.events.send(e);
            return;
        };
        let owner = self
            .lock()
            .values()
            .find(|w| w.rec.inner_id.as_ref() == Some(&j.id))
            .map(|w| w.rec.job.id.clone());
        if self.lock().values().any(|w| w.rec.past.contains(&j.id)) || self.double(&j) {
            return;
        }
        match owner {
            Some(id) => self.mirror(&id, *j).await,
            None => {
                let _ = self.events.send(ImportEvent::Job(j));
            }
        }
    }
    /// 本機接手的工作，狀態照抄，編號維持原本的。
    async fn mirror(&self, id: &str, j: ImportJob) {
        let end = !active(&j);
        // 交給本機之前就核對過了，不要再問一次。
        if let Some(i) = j.review.as_ref().filter(|r| !again(r)).and(Some(j.id.clone()))
            && let Some((me, a)) = self.arc().zip(self.get(id).and_then(|w| w.rec.answer))
        {
            tokio::spawn(async move {
                if let Err(e) = me
                    .inner
                    .confirm(
                        &i,
                        ConfirmRequest {
                            title: Some(a.title),
                            artist: Some(a.artist),
                            ..Default::default()
                        },
                    )
                    .await
                {
                    tracing::warn!("confirm import: {e}");
                }
            });
        }
        self.change(
            id,
            |r| r.job = ImportJob { id: r.job.id.clone(), created_at: r.job.created_at, ..j },
            end,
        )
        .await;
    }
    async fn catch_up(&self) {
        for j in self.inner.jobs().await {
            self.forward(ImportEvent::Job(Box::new(j))).await;
        }
    }
    /// 修改工作並通知。`save` 時同時寫入資料庫。
    pub(super) async fn change(&self, id: &str, f: impl FnOnce(&mut Rec), save: bool) {
        let rec = {
            let mut g = self.lock();
            let Some(w) = g.get_mut(id) else { return };
            f(&mut w.rec);
            if w.rec.job.state != JobState::WaitingForGpu {
                w.rec.job.gpu = None;
            }
            w.rec.clone()
        };
        if save {
            self.store(&rec).await;
        }
        let _ = self.events.send(ImportEvent::Job(Box::new(rec.job)));
    }
    async fn store(&self, r: &Rec) {
        let (id, json) = (r.job.id.clone(), serde_json::to_string(r));
        let done = match json { Ok(j) => self.db.write(move |c| Ok(c.execute("INSERT INTO compute_work(id,json) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET json=excluded.json", params![id, j])?)).await.map(drop), Err(e) => Err(e.into()) };
        if let Err(e) = done {
            tracing::error!("remote job: {e}");
        }
    }
    pub(super) fn get(&self, id: &str) -> Option<Work> {
        self.lock().get(id).cloned()
    }
    pub(super) fn heard(&self, id: &str) {
        if let Some(w) = self.lock().get_mut(id) {
            w.heard = Instant::now();
        }
    }
    fn part(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.kara"))
    }

    /// 這台自己跑不跑得動。偵測顯示卡要一點時間，結果保留十分鐘。
    pub(super) async fn capable(&self) -> bool {
        let tier = self.settings.read().unwrap_or_else(|e| e.into_inner()).models.tier;
        if matches!(tier, ModelTier::Off | ModelTier::Light) {
            return false;
        }
        if let Some((_, c)) = self
            .capable
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .filter(|x| x.0.elapsed() < Duration::from_secs(600))
        {
            return c;
        }
        let c = self
            .models
            .hardware()
            .await
            .is_ok_and(|h| matches!(h.recommended_tier, ModelTier::Max | ModelTier::Standard));
        *self.capable.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), c));
        c
    }
    async fn send_out(&self, r: &ImportRequest) -> bool {
        if r.mode != ImportMode::Full || self.hosts().is_empty() {
            return false;
        }
        // 曲庫已有同一個網址的歌，本機會直接回傳它。
        if let ImportSource::Url { url } = &r.source {
            let u = url.clone();
            let have = self.db.read(move |c| Ok(c.prepare("SELECT 1 FROM songs WHERE json_extract(json,'$.source.url')=?1 AND temporary=0 AND confirmed=1 AND json_extract(json,'$.mode') IS NOT 'simple'")?.exists([u])?)).await.unwrap_or(false);
            if have {
                return false;
            }
        }
        self.hands_out().await
    }
    fn spawn(&self, id: Id) {
        if let Some(me) = self.arc() {
            tokio::spawn(async move { me.run(&id).await });
        }
    }
    async fn run(&self, id: &str) {
        let Some(w) = self.get(id) else { return };
        let mut wait = Duration::from_secs(2);
        let mut lost: Option<Instant> = None;
        let mut moves = 0;
        loop {
            let from = Instant::now();
            let r = tokio::select! { biased; _ = w.cancel.cancelled() => return, r = self.attempt(id) => r };
            let e = match r {
                Ok(()) => return,
                Err(e) => e,
            };
            let heard = self.get(id).map_or(from, |w| w.heard);
            // 連上過一段時間才斷的，從斷線那時算起。
            if from.elapsed() > Duration::from_secs(60)
                || heard.saturating_duration_since(from) > Duration::from_secs(5)
            {
                (lost, moves) = (None, 0);
            }
            if from.elapsed() > Duration::from_secs(60) {
                wait = Duration::from_secs(2);
            }
            let since = *lost.get_or_insert(from.max(heard));
            let patience =
                Duration::from_millis(self.alone_ms.load(std::sync::atomic::Ordering::Relaxed))
                    .saturating_sub(since.elapsed());
            let several = self.hosts().len();
            // 還有其他主機時，短暫斷線先等，等不到才換一台。輪過一圈都不行就照只有一台時的做法。
            if several > 1
                && moves <= several
                && !w.fetches()
                && self.pass_on(id, &e, !patience.is_zero()).await
            {
                moves += 1;
                continue;
            }
            if !temporary(&e) {
                self.change(
                    id,
                    |r| {
                        (r.job.state, r.job.eta_ms, r.job.finished_at) =
                            (JobState::Failed, None, Some(now_ms()));
                        r.job.error = Some(e);
                        r.no_song();
                    },
                    true,
                )
                .await;
                return;
            }
            // 有人在現場等這首歌，不能一直等對方恢復連線：先在這台做，跑不動模型的就用簡易模式。
            if let Some(w) = self.get(id).filter(|w| {
                w.rec.req.for_room && !w.rec.client && !w.fetches() && patience.is_zero()
            }) {
                let mode = if self.capable().await { w.rec.req.mode } else { ImportMode::Simple };
                tracing::info!("the compute host is away; import {id} goes on here ({mode:?})");
                self.cancel_remote(&w.rec);
                match self
                    .take_over(id, ImportRequest { mode, ..w.rec.req.clone() }, w.rec.by.clone())
                    .await
                {
                    Ok(_) => return,
                    Err(e) => tracing::warn!("import {id} cannot go on here: {e}"),
                }
            }
            self.change(
                id,
                |r| {
                    (r.job.state, r.job.eta_ms) = (JobState::WaitingForHost, None);
                    r.job.error = Some(e);
                },
                true,
            )
            .await;
            tokio::select! { _ = w.cancel.cancelled() => return, _ = w.poke.notified() => {} _ = tokio::time::sleep(if several > 1 && !patience.is_zero() { wait.min(patience) } else { wait }) => {} }
            wait = (wait * 2).min(Duration::from_secs(60));
        }
    }
    /// 做一次，做到斷線或完成為止。每一步都記下來，下次從中斷的地方繼續。
    async fn attempt(&self, id: &str) -> SvcResult<()> {
        if let Some((song, by)) = self.get(id).and_then(|w| match w.rec.req.source {
            ImportSource::Library { song_id } => Some((song_id, w.rec.by)),
            _ => None,
        }) {
            let _slot = self.fetches.acquire().await.map_err(|_| offline("shutting down"))?;
            return self.fetch(id, &song, by).await;
        }
        let (conf, seat) = self.seat(id).await?;
        let host = Host::of(&conf).await?;
        let rec = self.get(id).ok_or_else(|| offline("job is gone"))?.rec;
        let mut remote = match rec.remote_id.clone() {
            Some(r) => r,
            None => self.submit_to(&host, id, &rec).await?,
        };
        self.change(
            id,
            |r| {
                r.job.host = Some(conf.name.clone());
                r.job.error = None;
            },
            true,
        )
        .await;
        loop {
            // 剛送出時對方可能還沒有這首歌，完成後再送一次。
            if let Some(j) = self.deliver(&host, id, &remote).await? {
                remote = j;
            }
            let done = match host
                .watch(&remote, |j| {
                    self.heard(id);
                    if let Some(j) = j {
                        self.follow(id, j);
                    }
                })
                .await
            {
                // 對方已經清掉這個工作，重新送出。
                Err(e) if e.code == ErrorCode::NotFound => {
                    self.forget_remote(id).await;
                    return Err(offline("the job is no longer on the compute host"));
                }
                r => r?,
            };
            if done.state != JobState::Done {
                // 下次重試要送新的工作。
                self.forget_remote(id).await;
                return Err(done.error.unwrap_or_else(|| {
                    ApiError::new(ErrorCode::Cancelled, "cancelled on the compute host")
                }));
            }
            self.follow(id, done);
            if self.get(id).is_none_or(|w| w.rec.answer.is_none_or(|a| a.sent)) {
                break;
            }
        }
        // 對方已經做完，讓下一首先開始。
        drop(seat);
        let _one = self.saving.acquire().await.map_err(|_| offline("shutting down"))?;
        let file = self.part(id);
        let got = host
            .download(&format!("/jobs/{remote}/archive"), &file, |a, b| {
                self.quiet(id, |j| {
                    j.state = JobState::Running;
                    j.progress = WORK + (0.98 - WORK) * a as f32 / b.max(1) as f32;
                })
            })
            .await;
        if let Err(e) = got {
            if e.code == ErrorCode::NotFound {
                self.forget_remote(id).await;
            }
            return Err(e);
        }
        let song = self.adopt(&file, &rec).await;
        client::discard(&file).await;
        let song = song?;
        // 先讓伺服器認得這首歌，再宣告完成。
        if let Err(e) = library::reindex(&self.db, &self.library(), &song).await {
            tracing::warn!("index {song}: {e}");
        }
        self.change(id, |r| r.job.song_id = Some(song.clone()), false).await;
        let _ = self.events.send(ImportEvent::SongChanged(song.clone()));
        let mine = library::read_json::<Song>(
            &library::dir(&self.library(), &song).map_err(plain)?.join("song.json"),
        )
        .ok()
        .flatten();
        let original = mine.as_ref().and_then(|s| {
            s.stems.get("original").or(s.stems.get("instrumental")).map(|a| a.path.clone())
        });
        // 曲庫原本就有的歌不必核對。
        let known = mine.is_none_or(|s| s.confirmed);
        self.change(
            id,
            |r| {
                r.job.review = r.job.review.take().filter(|v| !known || again(v));
                if let Some(v) = &mut r.job.review {
                    v.original = original;
                }
            },
            true,
        )
        .await;
        // 核對可能剛好在放進曲庫時送達。
        if let Some(a) = self.get(id).and_then(|w| w.rec.answer) {
            self.accept(&song, &a).await?;
        }
        self.change(
            id,
            |r| {
                r.replace = false;
                let j = &mut r.job;
                (j.state, j.progress, j.eta_ms, j.finished_at, j.error) =
                    (JobState::Done, 1.0, None, Some(now_ms()), None);
                for s in &mut j.stages {
                    if s.state != StageState::Skipped {
                        (s.state, s.progress) = (StageState::Done, 1.0);
                    }
                }
            },
            true,
        )
        .await;
        Ok(())
    }
    async fn forget_remote(&self, id: &str) {
        self.change(
            id,
            |r| {
                (r.remote_id, r.upload_id, r.key, r.sent) = (None, None, new_id(), false);
                if let Some(a) = &mut r.answer {
                    a.sent = false;
                }
            },
            true,
        )
        .await;
    }
    /// 把還沒送到的核對結果交給運算主機。它另開工作重做時回傳新的編號。
    async fn deliver(&self, host: &Host, id: &str, remote: &str) -> SvcResult<Option<Id>> {
        let Some(a) = self.get(id).and_then(|w| w.rec.answer).filter(|a| !a.sent) else {
            return Ok(None);
        };
        let r: SvcResult<ImportJob> =
            host.post(&format!("/jobs/{remote}/confirm"), &a.request()).await;
        let new = match r {
            Ok(j) => Some(j.id).filter(|j| j != remote),
            // 歌還沒下載好。
            Err(e)
                if e.code == ErrorCode::Conflict
                    && self.get(id).is_some_and(|w| w.rec.job.progress < WORK) =>
            {
                return Ok(None);
            }
            Err(e) if temporary(&e) => return Err(e),
            // 舊版的主機，或選的歌詞在那台已經找不到：歌名與歌手由這台記下來。
            Err(e) => {
                tracing::warn!("the compute host did not take the confirmation: {:?}", e.code);
                None
            }
        };
        let to = new.clone();
        self.change(
            id,
            move |r| {
                if let Some(a) = &mut r.answer {
                    a.sent = true;
                }
                if let Some(j) = to {
                    r.remote_id = Some(j);
                }
            },
            true,
        )
        .await;
        Ok(new)
    }
    /// 歌已經在這台：記下歌名與歌手，加入曲庫。
    async fn accept(&self, song: &str, a: &Answer) -> SvcResult<()> {
        let have = library::read_json::<Song>(
            &library::dir(&self.library(), song).map_err(plain)?.join("song.json"),
        )
        .map_err(plain)?
        .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "song not found"))?;
        if have.confirmed && have.title == a.title && have.artist == a.artist {
            return Ok(());
        }
        match self.inner.accept_song(song, &a.title, &a.artist).await {
            Some(r) => r?,
            None => {
                let (t, r) = (a.title.clone(), a.artist.clone());
                self.edit(song, move |s| {
                    (s.title, s.artist, s.confirmed) = (t.clone(), r.clone(), true)
                })
                .await?;
            }
        }
        if let Err(e) = library::reindex(&self.db, &self.library(), song).await {
            tracing::warn!("index {song}: {e}");
        }
        let _ = self.events.send(ImportEvent::SongChanged(song.into()));
        Ok(())
    }
    /// 這台要不要請人核對。
    fn asks(&self, rec: &Rec, r: &SongReview) -> bool {
        if rec.client {
            return rec.answer.is_none() || again(r);
        }
        if rec.req.temporary {
            return false;
        }
        if rec.answer.is_some() {
            return again(r);
        }
        if rec.named && r.doubts.is_empty() {
            return false;
        }
        match self.settings.read().unwrap_or_else(|e| e.into_inner()).import.confirm {
            ConfirmMode::Always => true,
            ConfirmMode::Unsure => !r.doubts.is_empty(),
            ConfirmMode::Never => false,
        }
    }
    /// 匯入程式重新啟動後，會替沒核對的歌另外列一個工作；這裡已經有原本的那一個。
    fn double(&self, j: &ImportJob) -> bool {
        j.stages.iter().all(|s| s.state == StageState::Skipped)
            && j.song_id.is_some()
            && self
                .lock()
                .values()
                .any(|w| w.rec.inner_id.is_none() && w.rec.job.song_id == j.song_id)
    }
    async fn submit_to(&self, host: &Host, id: &str, rec: &Rec) -> SvcResult<Id> {
        // 房間、歌單、一次性都是這台自己的事。是否保留由對方的設定決定。
        let mut req = ImportRequest { enqueue_room: None, playlist_id: None, ..rec.req.clone() };
        if let ImportSource::File { path } = &rec.req.source {
            let u = host.begin_upload(path.as_ref(), rec.upload_id.clone()).await?;
            let up = u.upload_id.clone();
            let x = up.clone();
            self.change(id, |r| r.upload_id = Some(x), true).await;
            host.finish_upload(path.as_ref(), u, |p| {
                self.quiet(id, |j| {
                    j.state = JobState::Running;
                    j.progress = p * 0.1;
                })
            })
            .await?;
            req.source = ImportSource::Upload { upload_id: up };
        }
        let me = self.write(super::server_id).await?;
        let via = rec
            .via
            .iter()
            .filter(|v| **v != me)
            .cloned()
            .chain([me.clone()])
            .collect::<Vec<_>>()
            .join(",");
        self.change(id, |r| r.sent = true, true).await;
        let j: ImportJob = match host.post(&format!("/jobs?key={}&via={via}", rec.key), &req).await
        {
            // 對方回覆了不收，那台沒有這個工作。
            Err(e) if e.code != ErrorCode::Offline => {
                self.change(id, |r| r.sent = false, true).await;
                return Err(e);
            }
            r => r?,
        };
        let r = j.id.clone();
        self.change(id, |x| x.remote_id = Some(r), true).await;
        Ok(j.id)
    }
    /// 只更新畫面，不寫資料庫。
    pub(super) fn quiet(&self, id: &str, f: impl FnOnce(&mut ImportJob)) {
        let job = {
            let mut g = self.lock();
            let Some(w) = g.get_mut(id) else { return };
            f(&mut w.rec.job);
            w.rec.job.clone()
        };
        let _ = self.events.send(ImportEvent::Job(Box::new(job)));
    }
    /// 抄錄對方的進度。內容來自另一台電腦，只取畫面需要的欄位。
    fn follow(&self, id: &str, r: ImportJob) {
        if let Some(s) = r.song_id.clone().filter(|s| crate::util::is_id(s))
            && let Some(w) = self.lock().get_mut(id)
        {
            w.rec.remote_song = Some(s);
        }
        let rec = self.get(id).map(|w| w.rec);
        let review = r
            .review
            .clone()
            .map(received)
            .filter(|v| rec.as_ref().is_some_and(|x| self.asks(x, v)));
        // 替別台轉交的，由那台決定要不要問。
        let ask = |q: &InfoRequest| {
            rec.as_ref().is_some_and(|r| r.client)
                || match self.settings().import.confirm {
                    ConfirmMode::Always => true,
                    ConfirmMode::Unsure => q.unclear(),
                    ConfirmMode::Never => false,
                }
        };
        let asks_name = r.asks_name.clone().filter(ask).map(|mut q| {
            q.guesses.truncate(10);
            for g in &mut q.guesses {
                g.title = g.title.chars().take(300).collect();
                g.artist = g.artist.chars().take(300).collect();
            }
            q
        });
        let answer = rec.and_then(|r| r.answer);
        self.quiet(id, |j| {
            j.review = review;
            j.state = if active(&r) { r.state } else { JobState::Running };
            let short = |s: String| s.chars().take(300).collect::<String>();
            if !r.title.is_empty() {
                j.title = short(r.title);
            }
            if !r.artist.is_empty() {
                j.artist = short(r.artist);
            }
            if let Some(a) = answer {
                (j.title, j.artist) = (a.title, a.artist);
            }
            if r.thumbnail.as_ref().is_some_and(|t| t.starts_with("https://")) {
                j.thumbnail = r.thumbnail;
            }
            j.asks_name = asks_name;
            (j.stages, j.eta_ms, j.needs_info, j.needs_models, j.gpu, j.notes) =
                (r.stages, r.eta_ms, r.needs_info, r.needs_models, r.gpu, r.notes);
            j.progress = r.progress.clamp(0.0, 1.0) * WORK;
        });
    }
    /// 把抓回來的歌放進曲庫。
    async fn adopt(&self, file: &std::path::Path, rec: &Rec) -> SvcResult<Id> {
        let info = self.archives.inspect(file.into(), "remote".into()).await?;
        let have = info.songs.first().and_then(|s| s.duplicate_of.clone());
        // 原本只有簡易版時，用完整製作的取代；其餘已有的不動。
        let old = match &have {
            Some(h) => {
                let h = h.clone();
                self.db.read(move |c| library::get(c, &h)).await.map_err(plain)?
            }
            None => None,
        };
        let replace = rec.replace || old.is_some_and(|s| s.mode == ImportMode::Simple);
        let out = self
            .archives
            .import(
                file.into(),
                vec![],
                if replace { OnDuplicate::Replace } else { OnDuplicate::Skip },
                rec.by.clone(),
            )
            .await?;
        let Some(id) = out.songs.into_iter().next() else {
            return Err(out.failed.into_iter().next().map_or_else(
                || ApiError::new(ErrorCode::NotFound, "the archive is empty"),
                |f| f.1,
            ));
        };
        if rec.req.temporary && have.is_none() {
            self.edit(&id, |s| s.temporary = true).await?;
        }
        // 還沒有人核對。先寫下來，之後才宣告這首歌，核對才不會被蓋掉。
        else if have.is_none()
            && self
                .get(&rec.job.id)
                .is_some_and(|w| w.rec.answer.is_none() && w.rec.job.review.is_some())
        {
            self.edit(&id, |s| s.confirmed = false).await?;
        }
        Ok(id)
    }
    pub(super) async fn edit(
        &self,
        id: &str,
        f: impl Fn(&mut Song) + Send + Clone + 'static,
    ) -> SvcResult<()> {
        if let Some(r) = self.inner.update_song(id, Box::new(f.clone())).await {
            return r;
        }
        let p = library::dir(&self.library(), id).map_err(plain)?.join("song.json");
        let mut s: Song = library::read_json(&p)
            .map_err(plain)?
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "song not found"))?;
        f(&mut s);
        library::write_json(&p, &library::SongFile { version: PACKAGE_VERSION, song: s })
            .map_err(plain)
    }
    /// 請對方停止工作。連不上時在背景重試一天，免得顯示卡白跑。
    pub(super) fn cancel_remote(&self, rec: &Rec) {
        let Some(h) = self.host_at(&rec.host_url) else { return };
        // 沒收到回應時不知道編號，用送出時的 key 找。
        let path = match &rec.remote_id {
            Some(id) => format!("/jobs/{id}"),
            None if rec.sent => format!("/jobs?key={}", rec.key),
            None => return,
        };
        let stop = self.stop.clone();
        tokio::spawn(async move {
            let mut wait = Duration::from_secs(5);
            let end = Instant::now() + Duration::from_secs(86_400);
            while Instant::now() < end {
                let r = async { Host::of(&h).await?.delete(&path).await }.await;
                match r {
                    Err(e) if temporary(&e) => {}
                    _ => return,
                }
                tokio::select! { _ = stop.cancelled() => return, _ = tokio::time::sleep(wait) => {} }
                wait = (wait * 2).min(Duration::from_secs(600));
            }
        });
    }
    /// 改由本機處理：正式的工作在匯入程式裡，這裡只負責轉達。
    async fn take_over(
        &self,
        id: &str,
        req: ImportRequest,
        by: Option<Id>,
    ) -> SvcResult<ImportJob> {
        let _order = self.handover.write().await;
        let j = self
            .inner
            .submit(ImportRequest { enqueue_room: None, playlist_id: None, ..req.clone() }, by)
            .await?;
        self.change(
            id,
            |r| {
                (r.inner_id, r.remote_id, r.upload_id, r.sent, r.req) =
                    (Some(j.id.clone()), None, None, false, req);
                r.job = ImportJob { id: r.job.id.clone(), created_at: r.job.created_at, ..j };
            },
            true,
        )
        .await;
        client::discard(&self.part(id)).await;
        self.get(id).map(|w| w.rec.job).ok_or_else(|| offline("job is gone"))
    }
    /// 替別台電腦處理的工作。這台也指定了處理新歌的主機時，再轉交一次；曾經過這台或轉太多次就在這台做。
    pub async fn submit_for(&self, r: ImportRequest, via: Vec<Id>) -> SvcResult<ImportJob> {
        let me = self.write(super::server_id).await?;
        if !via.contains(&me) && via.len() < super::MAX_HOPS && self.send_out(&r).await {
            return self.begin(r, None, None, true, via).await;
        }
        self.inner.submit_for_client(r).await
    }
    /// 開始把一首新歌交給別台。`from` 是歌曲庫的網址與名稱，下載時才有。
    async fn begin(
        &self,
        req: ImportRequest,
        by: Option<Id>,
        from: Option<(String, String)>,
        client: bool,
        via: Vec<Id>,
    ) -> SvcResult<ImportJob> {
        // 只有一台時不必等分配。
        let to = from.or_else(|| match &self.hosts()[..] {
            [h] => Some((h.url.clone(), h.name.clone())),
            _ => None,
        });
        let (host_url, host) = to.map_or((String::new(), None), |(u, n)| (u, Some(n)));
        let title = req
            .title
            .clone()
            .or_else(|| match &req.source {
                ImportSource::File { path } => {
                    std::path::Path::new(path).file_stem()?.to_str().map(str::to_string)
                }
                ImportSource::Url { url } => Some(url.clone()),
                ImportSource::Upload { .. } | ImportSource::Library { .. } => None,
            })
            .unwrap_or_default();
        let library_song = match &req.source {
            ImportSource::Library { song_id } => Some(song_id.clone()),
            _ => None,
        };
        let job = ImportJob {
            id: new_id(),
            library_song,
            review: None,
            needs_models: None,
            gpu: None,
            notes: vec![],
            song_id: None,
            title,
            artist: req.artist.clone().unwrap_or_default(),
            thumbnail: None,
            state: JobState::Queued,
            mode: ImportMode::Full,
            temporary: req.temporary,
            host,
            needs_info: None,
            for_room: req.for_room,
            asks_name: None,
            stages: vec![],
            progress: 0.0,
            eta_ms: None,
            error: None,
            requested_by: by.clone(),
            created_at: now_ms(),
            finished_at: None,
        };
        let rec = Rec {
            job: job.clone(),
            req,
            by,
            host_url,
            key: new_id(),
            sent: false,
            upload_id: None,
            remote_id: None,
            inner_id: None,
            past: vec![],
            replace: false,
            answer: None,
            named: false,
            client,
            via,
            remote_song: None,
        };
        self.store(&rec).await;
        self.lock().insert(
            job.id.clone(),
            Work {
                rec,
                poke: Default::default(),
                cancel: self.stop.child_token(),
                heard: Instant::now(),
            },
        );
        let _ = self.events.send(ImportEvent::Job(Box::new(job.clone())));
        self.spawn(job.id.clone());
        Ok(job)
    }
    /// 開始從歌曲庫下載一首歌。同一首歌共用一個工作。
    async fn begin_fetch(&self, song: Id, by: Option<Id>) -> SvcResult<ImportJob> {
        let h = self
            .library_host()
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "no library host"))?;
        let want = ImportSource::Library { song_id: song.clone() };
        if let Some(j) = self
            .lock()
            .values()
            .find(|w| active(&w.rec.job) && w.rec.req.source == want)
            .map(|w| w.rec.job.clone())
        {
            return Ok(j);
        }
        let i = song.clone();
        let s = self
            .read(move |c| library::get(c, &i))
            .await?
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "song not found"))?;
        let job = self
            .begin(
                ImportRequest {
                    title: Some(s.title),
                    artist: Some(s.artist),
                    ..super::library::request(&song)
                },
                by,
                Some((h.url, h.name)),
                false,
                vec![],
            )
            .await?;
        Ok(job)
    }
    /// 換一個取消用的記號重新開始。
    pub(super) fn restart(&self, id: &str) {
        if let Some(w) = self.lock().get_mut(id) {
            w.cancel.cancel();
            w.cancel = self.stop.child_token();
        }
        self.spawn(id.into());
    }
    pub(super) async fn drop_jobs(&self, which: impl Fn(&ImportRequest) -> bool, why: &str) {
        let ids: Vec<Id> = self
            .lock()
            .values()
            .filter(|w| active(&w.rec.job) && w.rec.inner_id.is_none() && which(&w.rec.req))
            .map(|w| {
                w.cancel.cancel();
                w.rec.job.id.clone()
            })
            .collect();
        for id in ids {
            self.change(
                &id,
                |r| {
                    (r.job.state, r.job.eta_ms, r.job.finished_at) =
                        (JobState::Failed, None, Some(now_ms()));
                    r.job.error = Some(ApiError::new(ErrorCode::WorkerUnavailable, why));
                    r.no_song();
                },
                true,
            )
            .await;
        }
    }
    pub(super) async fn read<T: Send + 'static>(
        &self,
        f: impl FnOnce(&rusqlite::Connection) -> ApiResult<T> + Send + 'static,
    ) -> SvcResult<T> {
        self.db.read(f).await.map_err(plain)
    }
    pub(super) async fn write<T: Send + 'static>(
        &self,
        f: impl FnOnce(&rusqlite::Connection) -> ApiResult<T> + Send + 'static,
    ) -> SvcResult<T> {
        self.db.write(f).await.map_err(plain)
    }
}

#[async_trait]
impl ImportService for Remote {
    async fn submit(&self, req: ImportRequest, by: Option<Id>) -> SvcResult<ImportJob> {
        let song = match &req.source {
            ImportSource::Library { song_id } => Some(song_id.clone()),
            ImportSource::Url { url } if req.mode == ImportMode::Full => {
                self.away_by_url(url).await
            }
            _ => None,
        };
        if let Some(song) = song {
            // 歌曲庫的歌已經知道多長。
            if let Some(max) = req.max_minutes {
                let i = song.clone();
                if self
                    .read(move |c| library::get(c, &i))
                    .await?
                    .is_some_and(|s| longer_than(s.duration_ms, max))
                {
                    return Err(ApiError::song_too_long(max));
                }
            }
            return self.begin_fetch(song, by).await;
        }
        if !self.send_out(&req).await {
            return self.inner.submit(req, by).await;
        }
        self.begin(req, by, None, false, vec![]).await
    }
    async fn jobs(&self) -> Vec<ImportJob> {
        let mut v = self.inner.jobs().await;
        v.retain(|j| !self.double(j));
        let g = self.lock();
        v.retain(|j| {
            !g.values()
                .any(|w| w.rec.inner_id.as_ref() == Some(&j.id) || w.rec.past.contains(&j.id))
        });
        v.extend(g.values().map(|w| w.rec.job.clone()));
        v
    }
    async fn cancel(&self, id: &str) -> SvcResult<()> {
        let Some(w) = self.get(id) else { return self.inner.cancel(id).await };
        if let Some(i) = &w.rec.inner_id {
            return self.inner.cancel(i).await;
        }
        if !active(&w.rec.job) {
            return Ok(());
        }
        w.cancel.cancel();
        self.cancel_remote(&w.rec);
        self.change(
            id,
            |r| {
                (r.job.state, r.job.eta_ms, r.job.error, r.job.finished_at) =
                    (JobState::Cancelled, None, None, Some(now_ms()));
                r.no_song();
            },
            true,
        )
        .await;
        client::discard(&self.part(id)).await;
        Ok(())
    }
    async fn retry(&self, id: &str, how: RetryAs) -> SvcResult<ImportJob> {
        let Some(w) = self.get(id) else { return self.inner.retry(id, how).await };
        let conflict = |m: &str| ApiError::new(ErrorCode::Conflict, m);
        let running = active(&w.rec.job);
        if !running {
            self.change(id, |r| r.req.max_minutes = how.max_minutes, true).await;
        }
        if let Some(i) = &w.rec.inner_id {
            let _order = self.handover.write().await;
            let j = self.inner.retry(i, how).await?;
            self.change(
                id,
                |r| {
                    r.switch(&j.id);
                    r.req.mode = j.mode;
                    r.job = ImportJob { id: r.job.id.clone(), created_at: r.job.created_at, ..j };
                },
                true,
            )
            .await;
            return Ok(self.get(id).map(|w| w.rec.job).unwrap_or(w.rec.job));
        }
        let fetch = matches!(w.rec.req.source, ImportSource::Library { .. });
        if fetch && self.library_host().is_none() {
            return Err(ApiError::new(ErrorCode::WorkerUnavailable, "no library host"));
        }
        let here = !fetch
            && (how.local || how.mode == Some(ImportMode::Simple) || self.hosts().is_empty());
        if here {
            if w.rec.job.state == JobState::Done {
                return Err(conflict("the song is already finished"));
            }
            w.cancel.cancel();
            if running {
                self.cancel_remote(&w.rec);
            }
            return self
                .take_over(
                    id,
                    ImportRequest {
                        mode: how.mode.unwrap_or(w.rec.req.mode),
                        max_minutes: how.max_minutes,
                        ..w.rec.req.clone()
                    },
                    w.rec.by.clone(),
                )
                .await;
        }
        match w.rec.job.state {
            // 使用者按了「再試一次」，不必等下一輪。
            JobState::WaitingForHost => w.poke.notify_one(),
            JobState::Done => return Err(conflict("the song is already finished")),
            _ if running => return Err(conflict("import is not finished")),
            _ => {
                self.change(
                    id,
                    |r| {
                        (r.job.state, r.job.error, r.job.finished_at, r.job.progress) =
                            (JobState::Queued, None, None, 0.0);
                        r.job.stages.clear();
                    },
                    true,
                )
                .await;
                self.restart(id);
            }
        }
        Ok(self.get(id).map(|w| w.rec.job).unwrap_or(w.rec.job))
    }
    async fn set_info(&self, id: &str, info: Option<SongInfo>) -> SvcResult<ImportJob> {
        let Some(w) = self.get(id) else { return self.inner.set_info(id, info).await };
        if let Some(i) = &w.rec.inner_id {
            let _order = self.handover.write().await;
            let j = self.inner.set_info(i, info).await?;
            // 有些匯入程式會另開一個工作來重做歌詞。
            let new = j.id != *i;
            if new {
                self.change(
                    id,
                    |r| {
                        r.switch(&j.id);
                        r.job =
                            ImportJob { id: r.job.id.clone(), created_at: r.job.created_at, ..j };
                    },
                    true,
                )
                .await;
            }
            return Ok(self.get(id).map(|w| w.rec.job).unwrap_or(w.rec.job));
        }
        // 還在等人核對時，兩種回答是同一件事。
        if w.rec.job.review.is_some() {
            let c = info.map_or_else(ConfirmRequest::default, |i| ConfirmRequest {
                title: Some(i.title),
                artist: Some(i.artist),
                lang: i.lang,
                lyrics: i.lyrics,
                candidate: None,
                ..Default::default()
            });
            return self.confirm(id, c).await;
        }
        let Some(remote) = &w.rec.remote_id else {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "the job has not reached the compute host yet",
            ));
        };
        let host =
            Host::of(&self.host_at(&w.rec.host_url).ok_or_else(|| offline("no compute host"))?)
                .await?;
        let body = match &info {
            Some(i) => serde_json::to_value(i)
                .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?,
            None => serde_json::json!({ "dismiss": true }),
        };
        let j: ImportJob = host.post(&format!("/jobs/{remote}/info"), &body).await?;
        let again = info.is_some() && !active(&w.rec.job);
        self.change(
            id,
            |r| {
                r.named |= info.is_some() && r.job.asks_name.is_some();
                (r.job.needs_info, r.job.asks_name) = (None, None);
                if let Some(i) = info {
                    (r.job.title, r.job.artist) = (i.title.clone(), i.artist.clone());
                    (r.req.title, r.req.artist) = (Some(i.title), Some(i.artist));
                }
                // 對方改好歌詞後要重新抓一次，取代這台的歌。
                if again {
                    (r.remote_id, r.replace) = (Some(j.id), true);
                    (r.job.state, r.job.error, r.job.finished_at, r.job.progress) =
                        (JobState::Queued, None, None, 0.0);
                }
            },
            true,
        )
        .await;
        if again {
            self.restart(id);
        }
        Ok(self.get(id).map(|w| w.rec.job).unwrap_or(w.rec.job))
    }
    async fn confirm(&self, id: &str, c: ConfirmRequest) -> SvcResult<ImportJob> {
        let Some(w) = self.get(id) else { return self.inner.confirm(id, c).await };
        let rec = &w.rec;
        if let Some(i) = &rec.inner_id {
            let _order = self.handover.write().await;
            let j = self.inner.confirm(i, c).await?;
            self.change(
                id,
                |r| {
                    r.switch(&j.id);
                    r.job = ImportJob { id: r.job.id.clone(), created_at: r.job.created_at, ..j };
                },
                true,
            )
            .await;
            return Ok(self.get(id).map(|w| w.rec.job).unwrap_or(w.rec.job));
        }
        if rec.req.temporary && !rec.client {
            return Err(ApiError::new(ErrorCode::Conflict, "one-off songs need no confirmation"));
        }
        let open = rec.job.review.as_ref();
        if open.is_none() && rec.remote_id.is_none() && rec.job.song_id.is_none() {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "the job has not reached the compute host yet",
            ));
        }
        let shown = open.map_or((&rec.job.title, &rec.job.artist), |r| (&r.title, &r.artist));
        let (title, artist) = (
            c.title.clone().unwrap_or_else(|| shown.0.clone()),
            c.artist.clone().unwrap_or_else(|| shown.1.clone()),
        );
        if title.is_empty() {
            return Err(ApiError::new(ErrorCode::InvalidInput, "no title"));
        }
        let named = title != *shown.0 || artist != *shown.1;
        let more = ConfirmRequest { title: None, artist: None, ..c };
        let work = more.lyrics.is_some() || more.candidate.is_some() || more.lang.is_some();
        let mut a = Answer { title, artist, more, sent: false };
        let done = rec.job.song_id.clone().filter(|_| !active(&rec.job));
        let (mut remote, mut restart) = (None, false);
        // 歌已經在這台而且只是確認沒錯，就不必麻煩對方。
        if done.is_none() || named || work {
            let r = match (&rec.remote_id, self.host_at(&rec.host_url)) {
                (Some(r), Some(h)) => {
                    async {
                        Host::of(&h)
                            .await?
                            .post::<ImportJob>(&format!("/jobs/{r}/confirm"), &a.request())
                            .await
                    }
                    .await
                }
                _ => Err(offline("no compute host")),
            };
            match r {
                Ok(j) => {
                    (a.sent, restart) = (
                        true,
                        done.is_some() && (active(&j) || Some(&j.id) != rec.remote_id.as_ref()),
                    );
                    remote = Some(j.id);
                }
                // 還沒完成的，等連得上再送。
                Err(e) if done.is_none() && (temporary(&e) || e.code == ErrorCode::Conflict) => {}
                // 對方已經沒有這首歌，或沒辦法連線：這台自己能做的就做。
                Err(e)
                    if done.is_some()
                        && !work
                        && (temporary(&e)
                            || matches!(e.code, ErrorCode::NotFound | ErrorCode::Conflict)) => {}
                Err(e)
                    if e.code == ErrorCode::NotFound
                        && done.is_some()
                        && a.more.candidate.is_none() =>
                {
                    let j = self
                        .inner
                        .confirm(done.as_deref().unwrap_or_default(), a.request())
                        .await?;
                    self.change(
                        id,
                        |r| {
                            (r.job.review, r.job.needs_info, r.job.title, r.job.artist) =
                                (None, None, a.title.clone(), a.artist.clone());
                            a.sent = true;
                            r.answer = Some(a);
                        },
                        true,
                    )
                    .await;
                    return Ok(j);
                }
                Err(e) => return Err(e),
            }
        }
        if let Some(s) = &done {
            self.accept(s, &a).await?;
        }
        self.change(
            id,
            |r| {
                (r.job.review, r.job.needs_info, r.job.title, r.job.artist) =
                    (None, None, a.title.clone(), a.artist.clone());
                // 對方若得從頭再做一次，也用同樣的內容。
                (r.req.title, r.req.artist) = (Some(a.title.clone()), Some(a.artist.clone()));
                if a.more.lyrics.is_some() {
                    r.req.lyrics = a.more.lyrics.clone();
                }
                if a.more.lang.is_some() {
                    r.req.lang = a.more.lang;
                }
                if restart {
                    (r.remote_id, r.replace) = (remote, true);
                    (r.job.state, r.job.error, r.job.finished_at, r.job.progress) =
                        (JobState::Queued, None, None, 0.0);
                }
                r.answer = Some(a);
            },
            true,
        )
        .await;
        if restart {
            self.restart(id);
        }
        Ok(self.get(id).map(|w| w.rec.job).unwrap_or(w.rec.job))
    }
    async fn accept_song(&self, song: &str, title: &str, artist: &str) -> Option<SvcResult<()>> {
        self.inner.accept_song(song, title, artist).await
    }
    // 曲庫裡的歌在這台修正，和重新處理、換歌詞相同。
    async fn review_song(&self, song: &str) -> SvcResult<SongFix> {
        self.inner.review_song(song).await
    }
    async fn fix_song(
        &self,
        song: &str,
        c: ConfirmRequest,
        by: Option<Id>,
    ) -> SvcResult<FixResult> {
        self.inner.fix_song(song, c, by).await
    }
    async fn undo_fix(&self, song: &str, discard_edits: bool) -> SvcResult<FixResult> {
        self.inner.undo_fix(song, discard_edits).await
    }
    fn watch_songs(&self, f: OnAir) {
        *self.singing.write().unwrap_or_else(|e| e.into_inner()) = Some(f.clone());
        self.inner.watch_songs(f);
    }
    async fn search_lyrics(&self, id: &str, s: LyricSearch) -> SvcResult<LyricSearchResult> {
        let Some(w) = self.get(id) else { return self.inner.search_lyrics(id, s).await };
        if let Some(i) = &w.rec.inner_id {
            return self.inner.search_lyrics(i, s).await;
        }
        let Some(remote) = &w.rec.remote_id else {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "the job has not reached the compute host yet",
            ));
        };
        let host =
            Host::of(&self.host_at(&w.rec.host_url).ok_or_else(|| offline("no compute host"))?)
                .await?;
        let mut r: LyricSearchResult = host.post(&format!("/jobs/{remote}/search"), &s).await?;
        r.candidates.truncate(100);
        for c in &mut r.candidates {
            for (t, n) in [(&mut c.title, 300), (&mut c.artist, 300), (&mut c.preview, 1000)] {
                *t = t.chars().take(n).collect();
            }
        }
        let words = s.query.unwrap_or_else(|| {
            format!(
                "{} {}",
                s.title.unwrap_or_else(|| w.rec.job.title.clone()),
                s.artist.unwrap_or_else(|| w.rec.job.artist.clone())
            )
            .trim()
            .into()
        });
        self.change(
            id,
            |r| {
                if let Some(v) = &mut r.job.review {
                    v.query = words;
                }
            },
            true,
        )
        .await;
        Ok(r)
    }
    async fn discard(&self, id: &str) -> SvcResult<()> {
        let Some(w) = self.get(id) else { return self.inner.discard(id).await };
        if let Some(i) = &w.rec.inner_id {
            return self.inner.discard(i).await;
        }
        if active(&w.rec.job) {
            self.cancel(id).await?;
        }
        if let Some(s) = &w.rec.job.song_id {
            let dir = library::dir(&self.library(), s).map_err(plain)?;
            if library::read_json::<Song>(&dir.join("song.json"))
                .ok()
                .flatten()
                .is_some_and(|s| !s.confirmed)
            {
                match self.inner.delete_song(s).await {
                    Some(r) => r?,
                    None => {
                        let _ = tokio::fs::remove_dir_all(&dir).await;
                    }
                }
                let _ = self.events.send(ImportEvent::SongChanged(s.clone()));
            }
        }
        if active(&w.rec.job) {
            self.change(id, |r| (r.job.song_id, r.job.review) = (None, None), true).await;
            return Ok(());
        }
        self.lock().remove(id);
        let id = id.to_string();
        self.write(move |c| Ok(c.execute("DELETE FROM compute_work WHERE id=?1", [&id])?))
            .await
            .map(drop)
    }
    async fn review(&self, id: &str) -> Option<SongReview> {
        match self.get(id) {
            Some(w) => w.rec.job.review,
            None => self.inner.review(id).await,
        }
    }
    async fn submit_for_client(&self, req: ImportRequest) -> SvcResult<ImportJob> {
        self.submit_for(req, vec![]).await
    }
    /// 運算主機要下載什麼由那台的擁有者決定，這裡只能選擇不下載的做法。
    async fn answer_models(
        &self,
        id: &str,
        answer: ModelAnswer,
        all: bool,
    ) -> SvcResult<ImportJob> {
        let Some(w) = self.get(id) else { return self.inner.answer_models(id, answer, all).await };
        if let Some(i) = &w.rec.inner_id {
            self.inner.answer_models(i, answer, all).await?;
            return Ok(self.get(id).map(|w| w.rec.job).unwrap_or(w.rec.job));
        }
        if answer == ModelAnswer::Download {
            return Err(ApiError::new(
                ErrorCode::Forbidden,
                "models on the compute host are installed by its owner",
            ));
        }
        let Some(remote) = &w.rec.remote_id else {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "the job has not reached the compute host yet",
            ));
        };
        let host =
            Host::of(&self.host_at(&w.rec.host_url).ok_or_else(|| offline("no compute host"))?)
                .await?;
        let _: ImportJob = host
            .post(&format!("/jobs/{remote}/models"), &serde_json::json!({ "answer": answer }))
            .await?;
        self.quiet(id, |j| j.needs_models = None);
        Ok(self.get(id).map(|w| w.rec.job).unwrap_or(w.rec.job))
    }
    async fn reprocess(
        &self,
        song: &str,
        stages: Vec<Stage>,
        by: Option<Id>,
    ) -> SvcResult<ImportJob> {
        self.inner.reprocess(song, stages, by).await
    }
    async fn lyric_candidates(&self, song: &str) -> SvcResult<Vec<LyricCandidate>> {
        self.inner.lyric_candidates(song).await
    }
    async fn apply_lyrics(
        &self,
        song: &str,
        choice: LyricChoice,
        by: Option<Id>,
        v: Option<&str>,
    ) -> SvcResult<ImportJob> {
        self.inner.apply_lyrics(song, choice, by, v).await
    }
    fn subscribe(&self) -> broadcast::Receiver<ImportEvent> {
        self.events.subscribe()
    }
    fn settings_changed(&self, s: &AppSettings) {
        let old = std::mem::replace(
            &mut *self.settings.write().unwrap_or_else(|e| e.into_inner()),
            s.clone(),
        );
        self.inner.settings_changed(s);
        let (was, now) = (&old.models.compute_hosts, &s.models.compute_hosts);
        if was != now
            && let Some(me) = self.arc()
        {
            let (gone, last) = (
                was.iter()
                    .filter(|h| !now.iter().any(|n| n.url == h.url))
                    .map(|h| h.url.clone())
                    .collect(),
                now.is_empty(),
            );
            tokio::spawn(async move {
                if last {
                    me.stop_sync().await;
                    me.drop_jobs(
                        |r| !matches!(r.source, ImportSource::Library { .. }),
                        "the compute host was disconnected",
                    )
                    .await
                } else {
                    me.hosts_changed(gone).await
                }
            });
        }
        if old.library_host != s.library_host
            && let Some(me) = self.arc()
        {
            let place = |s: &AppSettings| s.library_host.as_ref().map(|h| h.url.clone());
            let same = place(&old) == place(s);
            tokio::spawn(async move { me.library_changed(same).await });
        }
    }
    async fn update_song(&self, id: &str, f: SongEdit) -> Option<SvcResult<()>> {
        self.inner.update_song(id, f).await
    }
    async fn save_chart(&self, c: &Chart, v: Option<&str>) -> Option<SvcResult<String>> {
        self.inner.save_chart(c, v).await
    }
    async fn resolve_conflict(
        &self,
        song: &str,
        conflict: &str,
        use_heard: bool,
        v: Option<&str>,
    ) -> Option<SvcResult<(Vec<LyricConflict>, String)>> {
        self.inner.resolve_conflict(song, conflict, use_heard, v).await
    }
    async fn keep_song(&self, id: &str) -> Option<SvcResult<()>> {
        self.inner.keep_song(id).await
    }
    async fn delete_song(&self, id: &str) -> Option<SvcResult<()>> {
        self.inner.delete_song(id).await
    }
    async fn rescan(&self) -> SvcResult<()> {
        self.inner.rescan().await
    }
    async fn housekeeping(&self) {
        self.inner.housekeeping().await;
        self.tidy_soon();
        let old: Vec<Id> = {
            let mut g = self.lock();
            let old: Vec<Id> = g
                .values()
                .filter(|w| {
                    w.rec.job.review.is_none()
                        && w.rec.job.finished_at.is_some_and(|t| now_ms() - t > KEEP_FINISHED_MS)
                })
                .map(|w| w.rec.job.id.clone())
                .collect();
            for i in &old {
                g.remove(i);
            }
            old
        };
        let _ = self
            .db
            .write(move |c| {
                for i in &old {
                    c.execute("DELETE FROM compute_work WHERE id=?1", [i])?;
                }
                Ok(())
            })
            .await;
    }
    async fn shutdown(&self) {
        self.stop.cancel();
        self.inner.shutdown().await;
    }
}
