//! 有好幾台處理主機時，決定每首新歌交給哪一台。
//!
//! 一首歌從頭到尾在同一台做。哪一台有空就給哪一台；都在忙時在這裡排隊，不先堆到某一台。
//! 只有一台時不查詢狀態，直接送過去。
use super::{
    client,
    remote::{Remote, WORK},
};
use crate::services::*;
use kara_core::*;
use std::{
    collections::{BTreeSet, HashMap},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio::sync::Notify;

/// 一台電腦最多配對幾台處理主機。
pub const MAX_HOSTS: usize = 8;
/// 只有一台時同時送出的首數。主機一次只跑一兩首，多送沒有好處。
const ALONE: usize = 4;
/// 排隊時，狀態多久重新問一次。
const FRESH: Duration = Duration::from_secs(3);
/// 每台都在忙別人的工作時，等這麼久就先排到最閒的那台，免得一直輪不到。
const CROWDED: Duration = Duration::from_secs(30);
/// 連得上卻做不了的主機，先讓其他台做這麼久。
const REST: Duration = Duration::from_secs(60);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// 上次問到的狀態。`others` 是不屬於這台的工作數。
#[derive(Clone)]
struct Seen {
    status: SvcResult<ComputeStatus>,
    others: usize,
    at: Instant,
}
/// 排隊的順序：替房間點的先，其餘依加入時間。
type Place = (bool, u64, Id);
#[derive(Default)]
pub(super) struct Pool {
    /// 正在各台進行的工作。
    seats: Mutex<HashMap<u64, (Id, String)>>,
    line: Mutex<BTreeSet<Place>>,
    seen: Mutex<HashMap<String, Seen>>,
    rest: Mutex<HashMap<String, Instant>>,
    asking: tokio::sync::Mutex<()>,
    turn: Notify,
    next: AtomicU64,
}
/// 占用一台主機的一個位置，丟掉時讓給下一首。
pub(super) struct Seat {
    pool: Arc<Pool>,
    n: u64,
}
impl Drop for Seat {
    fn drop(&mut self) {
        lock(&self.pool.seats).remove(&self.n);
        self.pool.turn.notify_waiters();
    }
}
struct InLine {
    pool: Arc<Pool>,
    place: Place,
}
impl Drop for InLine {
    fn drop(&mut self) {
        lock(&self.pool.line).remove(&self.place);
        self.pool.turn.notify_waiters();
    }
}
impl Pool {
    fn sit(self: &Arc<Self>, seats: &mut HashMap<u64, (Id, String)>, job: &str, url: &str) -> Seat {
        let n = self.next.fetch_add(1, Relaxed);
        seats.insert(n, (job.into(), url.into()));
        Seat { pool: self.clone(), n }
    }
    fn refused(&self, url: &str) -> bool {
        lock(&self.seen)
            .get(url)
            .is_some_and(|s| matches!(&s.status, Err(e) if e.code == ErrorCode::Unauthorized))
    }
}
/// 等級高的、有顯示卡的先做。舊版沒有回報等級。
fn speed(s: &ComputeStatus) -> (u8, bool) {
    let gpu = s.gpu.is_some() || s.hosts.iter().chain(&s.path).any(|h| h.gpu.is_some());
    (
        match s.tier {
            Some(ModelTier::Max) => 3,
            Some(ModelTier::Standard) => 2,
            None if gpu => 2,
            _ => 1,
        },
        gpu,
    )
}
fn usable(s: &Seen) -> SvcResult<&ComputeStatus> {
    match &s.status {
        Ok(s) if s.process => Ok(s),
        Ok(_) => Err(ApiError::new(
            ErrorCode::FeatureDisabled,
            "the computer does not process songs for others",
        )),
        Err(e) => Err(e.clone()),
    }
}

impl Remote {
    pub fn hosts(&self) -> Vec<ComputeHost> {
        self.settings().models.compute_hosts.clone()
    }
    pub(super) fn host_at(&self, url: &str) -> Option<ComputeHost> {
        self.settings().models.compute_hosts.iter().find(|h| h.url == url).cloned()
    }
    /// 新歌會不會交給別台。
    pub async fn hands_out(&self) -> bool {
        let prefer = {
            let s = self.settings();
            if s.models.compute_hosts.is_empty() {
                return false;
            }
            s.models.prefer_hosts
        };
        prefer || !self.capable().await
    }
    /// 一次能處理幾首，以及用哪個等級。把新歌分給別台時，以那幾台為準。
    pub async fn capacity(&self, auto: Option<ModelTier>) -> (u32, Option<ModelTier>) {
        let m = self.settings().models.clone();
        if !self.hands_out().await {
            return (
                u32::from(m.parallel_jobs).clamp(1, 4),
                if m.tier == ModelTier::Auto { auto } else { Some(m.tier) },
            );
        }
        let seen = lock(&self.pool.seen);
        let known: Vec<_> =
            m.compute_hosts.iter().map(|h| seen.get(&h.url).and_then(|s| usable(s).ok())).collect();
        (
            known.iter().map(|s| s.map_or(1, |s| s.parallel.max(1))).sum(),
            known.iter().flatten().max_by_key(|s| speed(s)).and_then(|s| s.tier),
        )
    }
    /// 問一台主機的狀態，順便記下來給排隊用。
    pub async fn ask_host(&self, h: &ComputeHost, hops: usize) -> SvcResult<ComputeStatus> {
        let r = client::status(h, hops).await;
        self.note(&h.url, r.clone());
        r
    }
    pub(super) fn note(&self, url: &str, status: SvcResult<ComputeStatus>) {
        let ours = self.jobs_at(url) as u32;
        let others =
            status.as_ref().map_or(0, |s| s.busy.unwrap_or(s.queued).saturating_sub(ours)) as usize;
        lock(&self.pool.seen).insert(url.into(), Seen { status, others, at: Instant::now() });
    }
    /// 那台伺服器的編號，問過才知道。
    pub fn seen_id(&self, url: &str) -> Option<Id> {
        lock(&self.pool.seen)
            .get(url)?
            .status
            .as_ref()
            .ok()?
            .path
            .first()
            .map(|h| h.id.clone())
            .filter(|i| !i.is_empty())
    }
    /// 做到一半卻回報做不了，先讓其他台做。
    pub(super) fn rest(&self, url: &str) {
        lock(&self.pool.rest).insert(url.into(), Instant::now() + REST);
    }
    async fn look(&self, hosts: &[ComputeHost]) {
        let _one = self.pool.asking.lock().await;
        let old: Vec<&ComputeHost> = {
            let g = lock(&self.pool.seen);
            hosts.iter().filter(|h| g.get(&h.url).is_none_or(|s| s.at.elapsed() > FRESH)).collect()
        };
        futures_util::future::join_all(old.into_iter().map(|h| self.ask_host(h, super::MAX_HOPS)))
            .await;
    }
    /// 除了 `url` 以外，還有沒有能處理新歌的主機。
    pub(super) async fn others_up(&self, url: &str) -> bool {
        let rest: Vec<ComputeHost> = self.hosts().into_iter().filter(|h| h.url != url).collect();
        self.look(&rest).await;
        let g = lock(&self.pool.seen);
        rest.iter().any(|h| g.get(&h.url).is_some_and(|s| usable(s).is_ok()))
    }
    /// 除了 `url` 以外，還有沒有配對仍然有效的主機，不論現在連不連得上。
    pub(super) fn others_paired(&self, url: &str) -> bool {
        self.hosts().iter().any(|h| h.url != url && !self.pool.refused(&h.url))
    }

    /// 找一台做這首歌，都在忙就等。已經送出的接著在同一台做。
    pub(super) async fn seat(&self, id: &str) -> SvcResult<(ComputeHost, Seat)> {
        let gone = || ApiError::new(ErrorCode::Offline, "job is gone");
        let rec = self.get(id).ok_or_else(gone)?.rec;
        if rec.placed()
            && let Some(h) = self.host_at(&rec.host_url)
        {
            let s = self.pool.sit(&mut lock(&self.pool.seats), id, &h.url);
            return Ok((h, s));
        }
        let place = (!rec.req.for_room, rec.job.created_at.max(0.0) as u64, rec.job.id.clone());
        lock(&self.pool.line).insert(place.clone());
        let line = InLine { pool: self.pool.clone(), place };
        let from = Instant::now();
        loop {
            let turn = self.pool.turn.notified();
            tokio::pin!(turn);
            turn.as_mut().enable();
            if lock(&self.pool.line).first() == Some(&line.place) {
                let hosts = self.hosts();
                if hosts.len() > 1 {
                    self.look(&hosts).await;
                }
                if let Some((h, seat)) =
                    self.choose(id, &hosts, rec.req.for_room, from.elapsed())?
                {
                    if rec.host_url != h.url {
                        let (u, n) = (h.url.clone(), h.name.clone());
                        self.change(
                            id,
                            move |r| {
                                r.unplace();
                                r.host_url = u;
                                r.job.host = Some(n);
                            },
                            true,
                        )
                        .await;
                    }
                    return Ok((h, seat));
                }
                // 有主機能用，只是還沒輪到。
                self.heard(id);
            }
            tokio::select! { _ = turn => {} _ = tokio::time::sleep(Duration::from_secs(2)) => {} }
        }
    }
    fn choose(
        &self,
        id: &str,
        hosts: &[ComputeHost],
        room: bool,
        waited: Duration,
    ) -> SvcResult<Option<(ComputeHost, Seat)>> {
        if hosts.is_empty() {
            return Err(ApiError::new(ErrorCode::WorkerUnavailable, "no compute host"));
        }
        let mut seats = lock(&self.pool.seats);
        let on = self.occupied(&seats, hosts.len() > 1);
        // 房間點的歌不等只加入曲庫的歌：主機會讓它先做。
        let count = |u: &str| {
            let v = on.values().filter(|x| x.0 == u);
            let all = v.clone().count();
            (all, v.filter(|x| x.1).count())
        };
        if let [h] = hosts {
            let (all, rooms) = count(&h.url);
            return Ok((if room { rooms } else { all } < ALONE)
                .then(|| (h.clone(), self.pool.sit(&mut seats, id, &h.url))));
        }
        let seen = lock(&self.pool.seen);
        let (mut up, mut down) = (vec![], None::<ApiError>);
        for (n, h) in hosts.iter().enumerate() {
            match seen.get(&h.url).map(|s| (usable(s), s.others)) {
                Some((Ok(s), others)) => up.push((n, h, s, others)),
                // 可能自己恢復的優先：這首歌值得等。
                Some((Err(e), _))
                    if down
                        .as_ref()
                        .is_none_or(|d| client::temporary(&e) && !client::temporary(d)) =>
                {
                    down = Some(e)
                }
                _ => {}
            }
        }
        if up.is_empty() {
            return Err(down.unwrap_or_else(|| {
                ApiError::new(ErrorCode::Offline, "no compute host can be reached")
            }));
        }
        {
            let g = lock(&self.pool.rest);
            let tired = |u: &str| g.get(u).is_some_and(|t| *t > Instant::now());
            if up.iter().any(|x| !tired(&x.1.url)) {
                up.retain(|x| !tired(&x.1.url));
            }
        }
        let best = up
            .into_iter()
            .filter_map(|(n, h, s, others)| {
                let ((all, rooms), cap) = (count(&h.url), s.parallel.max(1) as usize);
                let load = all + others;
                (load < cap || room && rooms < cap || waited > CROWDED && all < cap)
                    .then_some(((load * 100 / cap, std::cmp::Reverse(speed(s)), n), h))
            })
            .min_by_key(|x| x.0);
        Ok(best.map(|(_, h)| (h.clone(), self.pool.sit(&mut seats, id, &h.url))))
    }
    /// 工作 → 在哪一台、是不是替房間點的。等使用者決定模型的不佔位置。`waiting` 時包含已經送出、正在等對方恢復連線的。
    fn occupied(
        &self,
        seats: &HashMap<u64, (Id, String)>,
        waiting: bool,
    ) -> HashMap<Id, (String, bool)> {
        let g = self.lock();
        let mut on: HashMap<Id, (String, bool)> = seats
            .values()
            .filter_map(|(j, u)| {
                let w = g.get(j)?;
                (w.rec.job.state != JobState::WaitingForModels)
                    .then(|| (j.clone(), (u.clone(), w.rec.req.for_room)))
            })
            .collect();
        if waiting {
            for w in g.values().filter(|w| w.rec.working()) {
                on.entry(w.rec.job.id.clone())
                    .or_insert_with(|| (w.rec.host_url.clone(), w.rec.req.for_room));
            }
        }
        on
    }
    /// 那台正在替這台做的歌曲數。
    pub fn jobs_at(&self, url: &str) -> usize {
        self.lock().values().filter(|w| w.rec.host_url == url && w.rec.working()).count()
    }

    /// 這台主機不行了，換一台從頭做。回傳 false 代表留在原本那台等。
    pub(super) async fn pass_on(&self, id: &str, e: &ApiError, patient: bool) -> bool {
        let Some(rec) = self.get(id).map(|w| w.rec).filter(|r| self.host_at(&r.host_url).is_some())
        else {
            return false;
        };
        let refused = e.code == ErrorCode::Unauthorized;
        if !refused && !client::temporary(e) {
            return false;
        }
        if refused || e.code == ErrorCode::Offline {
            self.note(&rec.host_url, Err(e.clone()));
        } else {
            self.rest(&rec.host_url);
        }
        if refused {
            if !self.others_paired(&rec.host_url) {
                return false;
            }
        } else if rec.placed() && patient || !self.others_up(&rec.host_url).await {
            return false;
        }
        // 對方恢復連線後不要再做同一首。配對取消時，那台已經自己停了。
        if rec.placed() && !refused {
            self.cancel_remote(&rec);
        }
        tracing::info!("import {id} moves to another compute host: {:?}", e.code);
        self.change(id, |r| r.unplace(), true).await;
        true
    }
    /// 主機的清單改了：交給已移除的那幾台的歌，換一台做。
    pub(super) async fn hosts_changed(&self, gone: Vec<String>) {
        for u in &gone {
            lock(&self.pool.seen).remove(u);
            lock(&self.pool.rest).remove(u);
        }
        let ids: Vec<Id> = self
            .lock()
            .values()
            .filter(|w| {
                active(&w.rec.job)
                    && w.rec.inner_id.is_none()
                    && !matches!(w.rec.req.source, ImportSource::Library { .. })
                    && gone.contains(&w.rec.host_url)
            })
            .map(|w| {
                w.cancel.cancel();
                w.rec.job.id.clone()
            })
            .collect();
        for id in ids {
            self.change(&id, |r| r.unplace(), true).await;
            self.restart(&id);
        }
        // 等著恢復連線的，新加入的主機可能可以做。
        for w in self.lock().values().filter(|w| w.rec.job.state == JobState::WaitingForHost) {
            w.poke.notify_one();
        }
        self.pool.turn.notify_waiters();
    }
    /// 給設定畫面的清單。
    pub async fn host_states(&self) -> Vec<ComputeHostState> {
        let all = self.hosts();
        let st = futures_util::future::join_all(all.iter().map(|h| self.ask_host(h, 0))).await;
        all.into_iter()
            .zip(st)
            .map(|(h, s)| ComputeHostState {
                jobs: self.jobs_at(&h.url) as u32,
                status: s.unwrap_or_else(|e| client::unreachable(&h, e)),
                url: h.url,
                name: h.name,
            })
            .collect()
    }
}
impl super::remote::Rec {
    /// 已經送到某一台，或正在上傳。
    pub(super) fn placed(&self) -> bool {
        self.sent || self.remote_id.is_some() || self.upload_id.is_some()
    }
    /// 正由那台處理。做完、只差抓回來的不算。
    fn working(&self) -> bool {
        active(&self.job)
            && self.inner_id.is_none()
            && self.placed()
            && self.job.progress < WORK
            && self.job.state != JobState::WaitingForModels
    }
    /// 回到還沒交給任何一台的樣子。使用者回答過的內容留著，之後再送一次。
    pub(super) fn unplace(&mut self) {
        (self.host_url, self.key) = (String::new(), crate::util::new_id());
        (self.sent, self.upload_id, self.remote_id, self.remote_song) = (false, None, None, None);
        if let Some(a) = &mut self.answer {
            a.sent = false;
        }
        let j = &mut self.job;
        (j.host, j.state, j.progress, j.eta_ms, j.error) =
            (None, JobState::Queued, 0.0, None, None);
        (j.needs_info, j.asks_name, j.needs_models, j.review) = (None, None, None, None);
        j.stages.clear();
        j.notes.clear();
    }
}
