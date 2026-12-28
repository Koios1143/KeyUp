//! Decides which host gets each new song when there are several processing hosts.
//!
//! A song is processed on the same machine from start to finish. Whichever host is free gets it;
//! when all are busy it queues here rather than piling up on one of them. With only one, the status
//! is not queried and songs are sent straight away.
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

/// The maximum number of processing hosts one computer can pair with.
pub const MAX_HOSTS: usize = 8;
/// Number of songs sent at once when there is only one host. A host runs only one or two at a time,
/// so sending more gains nothing.
const ALONE: usize = 4;
/// While queuing, how often the status is asked again.
const FRESH: Duration = Duration::from_secs(3);
/// When every host is busy with other people's work, after waiting this long queue at the idlest
/// one, so the turn does not keep passing by.
const CROWDED: Duration = Duration::from_secs(30);
/// For a host that is reachable but cannot do the work, let the others work for this long first.
const REST: Duration = Duration::from_secs(60);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The status from the last query. `others` is the number of jobs that do not belong to this
/// machine.
#[derive(Clone)]
struct Seen {
    status: SvcResult<ComputeStatus>,
    others: usize,
    at: Instant,
}
/// Queue order: room requests first, the rest by time added.
type Place = (bool, u64, Id);
#[derive(Default)]
pub(super) struct Pool {
    /// Jobs in progress on each host.
    seats: Mutex<HashMap<u64, (Id, String)>>,
    line: Mutex<BTreeSet<Place>>,
    seen: Mutex<HashMap<String, Seen>>,
    rest: Mutex<HashMap<String, Instant>>,
    asking: tokio::sync::Mutex<()>,
    turn: Notify,
    next: AtomicU64,
}
/// Occupies one slot on a host, and gives it to the next song when dropped.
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
/// Higher tiers and hosts with graphics cards go first. Older versions do not report a tier.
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
    /// Whether new songs are handed to another machine.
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
    /// How many songs can be processed at once, and at what tier. When new songs are handed to
    /// other machines, theirs apply.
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
    /// Asks a host for its status and records it for queuing.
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
    /// That server's id, known only after asking.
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
    /// It reported midway that it cannot do the work, so let others do it first.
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
    /// Whether there is any host other than `url` that can process new songs.
    pub(super) async fn others_up(&self, url: &str) -> bool {
        let rest: Vec<ComputeHost> = self.hosts().into_iter().filter(|h| h.url != url).collect();
        self.look(&rest).await;
        let g = lock(&self.pool.seen);
        rest.iter().any(|h| g.get(&h.url).is_some_and(|s| usable(s).is_ok()))
    }
    /// Whether there is any host other than `url` whose pairing is still valid, reachable or not.
    pub(super) fn others_paired(&self, url: &str) -> bool {
        self.hosts().iter().any(|h| h.url != url && !self.pool.refused(&h.url))
    }

    /// Finds a host for this song and waits if all are busy. Ones already sent continue on the same
    /// host.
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
                // There is a usable host, it just is not this song's turn yet.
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
        // Room requests do not wait for songs only being added to the library: the host does them
        // first.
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
                // Ones that may recover on their own come first: this song is worth waiting for.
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
    /// Job → which host, and whether it was requested for a room. Jobs waiting for the user's model
    /// decision take no slot. With `waiting`, includes those already sent and waiting for the other
    /// side to reconnect.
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
    /// Number of songs that host is processing for this machine.
    pub fn jobs_at(&self, url: &str) -> usize {
        self.lock().values().filter(|w| w.rec.host_url == url && w.rec.working()).count()
    }

    /// This host is no good; start over on another. Returning false means staying and waiting on
    /// the original one.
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
        // The other side should not process the same song again after reconnecting. When unpaired,
        // that machine has already stopped on its own.
        if rec.placed() && !refused {
            self.cancel_remote(&rec);
        }
        tracing::info!("import {id} moves to another compute host: {:?}", e.code);
        self.change(id, |r| r.unplace(), true).await;
        true
    }
    /// The host list changed: songs given to the removed hosts move to another.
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
        // Ones waiting to reconnect may be doable by a newly added host.
        for w in self.lock().values().filter(|w| w.rec.job.state == JobState::WaitingForHost) {
            w.poke.notify_one();
        }
        self.pool.turn.notify_waiters();
    }
    /// The list for the settings screen.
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
    /// Already sent to a host, or being uploaded.
    pub(super) fn placed(&self) -> bool {
        self.sent || self.remote_id.is_some() || self.upload_id.is_some()
    }
    /// Being processed by that host. Finished ones only waiting to be fetched do not count.
    fn working(&self) -> bool {
        active(&self.job)
            && self.inner_id.is_none()
            && self.placed()
            && self.job.progress < WORK
            && self.job.state != JobState::WaitingForModels
    }
    /// Returns to the state of not yet given to any host. What the user answered is kept and sent
    /// again later.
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
