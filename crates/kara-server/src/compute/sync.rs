//! Sync before going out: downloads the playlists shared by the processing host to this machine. It
//! can be interrupted and resumes next time; songs already present are skipped.
use super::{
    SharedPlaylist, SongRef,
    client::{self, Host, temporary},
    remote::Remote,
};
use crate::{db, error::ApiResult, playlists, services::*, util::now_ms};
use kara_core::*;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

const META: &str = "compute_sync";
#[derive(Clone, Serialize, Deserialize)]
struct Rec {
    view: ComputeSync,
    by: Id,
    /** Playlist on the other side → playlist on this machine. */
    lists: HashMap<Id, Id>,
}
#[derive(Default)]
pub struct Sync {
    rec: Mutex<Option<Rec>>,
    cancel: Mutex<Option<CancellationToken>>,
    /** Before starting a new sync, wait for the old one to actually stop. */
    one: tokio::sync::Mutex<()>,
}
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The same song already on this machine. The rules are the same as when importing `.kara`: same
/// id, same source, or same name with a similar length.
pub(super) fn have(c: &Connection, s: &SongRef) -> ApiResult<Option<Id>> {
    let by_id = c
        .prepare_cached("SELECT id FROM songs WHERE id=?1 AND temporary=0 AND away=0")?
        .query_row([&s.id], |r| r.get(0))
        .optional()?;
    if by_id.is_some() {
        return Ok(by_id);
    }
    if let Some(x) = &s.external_id
        && let Some(i) = crate::library::by_source(c, s.platform, x)?
        && !crate::library::get(c, &i)?.is_none_or(|s| s.away)
    {
        return Ok(Some(i));
    }
    let mut q = c.prepare_cached("SELECT id,json_extract(json,'$.title'),json_extract(json,'$.artist') FROM songs WHERE temporary=0 AND away=0 AND abs(json_extract(json,'$.duration_ms')-?1)<=1000")?;
    let key = |t: &str, a: &str| (t.trim().to_lowercase(), a.trim().to_lowercase());
    let rows = q
        .query_map([s.duration_ms], |r| {
            Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows.into_iter().find(|r| key(&r.1, &r.2) == key(&s.title, &s.artist)).map(|r| r.0))
}

impl Remote {
    async fn songs(&self, h: &Host, list: &str) -> SvcResult<Vec<(SongRef, Option<Id>)>> {
        if !crate::util::is_id(list) {
            return Err(ApiError::new(ErrorCode::InvalidInput, "bad playlist id"));
        }
        let v: Vec<SongRef> = h.get(&format!("/playlists/{list}/songs")).await?;
        self.read(move |c| {
            v.into_iter()
                .filter(|s| crate::util::is_id(&s.id))
                .map(|s| {
                    let x = have(c, &s)?;
                    Ok((s, x))
                })
                .collect()
        })
        .await
    }
    /// The playlists the other side shares, and how much this machine is still missing.
    pub async fn host_playlists(&self) -> SvcResult<Vec<ComputePlaylist>> {
        let hosts = self.hosts();
        if hosts.is_empty() {
            return Err(ApiError::new(ErrorCode::NotFound, "no compute host"));
        }
        let all = futures_util::future::join_all(hosts.iter().map(|c| async move {
            let h = Host::of(c).await?;
            let mut out = vec![];
            for l in h.get::<Vec<SharedPlaylist>>("/playlists").await? {
                let missing: Vec<f64> = self
                    .songs(&h, &l.id)
                    .await?
                    .into_iter()
                    .filter(|s| s.1.is_none())
                    .map(|s| s.0.bytes)
                    .collect();
                out.push(ComputePlaylist {
                    id: l.id,
                    name: l.name,
                    host: c.name.clone(),
                    count: l.count,
                    missing: missing.len() as u32,
                    missing_bytes: missing.iter().sum(),
                });
            }
            Ok::<_, ApiError>(out)
        }))
        .await;
        // When one machine is unreachable, the others are still listed.
        if all.iter().any(Result::is_ok) {
            return Ok(all.into_iter().flatten().flatten().collect());
        }
        all.into_iter().next().unwrap_or_else(|| Ok(vec![]))
    }
    pub fn sync_state(&self) -> Option<ComputeSync> {
        lock(&self.sync.rec).as_ref().map(|r| r.view.clone())
    }
    fn update(&self, f: impl FnOnce(&mut Rec)) {
        if let Some(r) = lock(&self.sync.rec).as_mut() {
            f(r);
        }
    }
    async fn save(&self) {
        let Some(r) = lock(&self.sync.rec).clone() else { return };
        let done = self.write(move |c| db::meta_set(c, META, &serde_json::to_string(&r)?)).await;
        if let Err(e) = done {
            tracing::error!("sync: {e}");
        }
    }
    pub(super) async fn resume_sync(&self) {
        let Ok(Some(r)) = self
            .read(|c| Ok(db::meta_get(c, META)?.and_then(|v| serde_json::from_str::<Rec>(&v).ok())))
            .await
        else {
            return;
        };
        let go = matches!(r.view.state, SyncState::Running | SyncState::Waiting);
        *lock(&self.sync.rec) = Some(r);
        if go {
            self.launch();
        }
    }
    pub async fn start_sync(&self, ids: Vec<Id>, by: Id) -> SvcResult<ComputeSync> {
        if ids.is_empty() || ids.len() > 200 {
            return Err(ApiError::new(ErrorCode::InvalidInput, "choose at least one playlist"));
        }
        if self.hosts().is_empty() {
            return Err(ApiError::new(ErrorCode::NotFound, "no compute host"));
        }
        let view = ComputeSync {
            state: SyncState::Running,
            playlist_ids: ids,
            done: 0,
            total: 0,
            bytes_done: 0.0,
            bytes_total: 0.0,
            eta_ms: None,
            error: None,
        };
        {
            let mut g = lock(&self.sync.rec);
            // Playlists synced before keep using the same one.
            let lists = g.take().map(|r| r.lists).unwrap_or_default();
            *g = Some(Rec { view: view.clone(), by, lists });
        }
        self.save().await;
        self.launch();
        Ok(view)
    }
    fn launch(&self) {
        let c = self.stop.child_token();
        if let Some(old) = lock(&self.sync.cancel).replace(c.clone()) {
            old.cancel();
        }
        let Some(me) = self.arc() else { return };
        tokio::spawn(async move {
            let _one = me.sync.one.lock().await;
            let mut wait = Duration::from_secs(2);
            loop {
                let from = Instant::now();
                let r =
                    tokio::select! { biased; _ = c.cancelled() => return, r = me.sync_once() => r };
                match r {
                    Ok(()) => {
                        me.update(|r| {
                            r.view.eta_ms = None;
                            r.view.state = if r.view.error.is_some() {
                                SyncState::Failed
                            } else {
                                SyncState::Done
                            };
                        });
                        me.save().await;
                        return;
                    }
                    Err(e) if temporary(&e) => {
                        me.update(|r| {
                            (r.view.state, r.view.error, r.view.eta_ms) =
                                (SyncState::Waiting, Some(e), None)
                        });
                        me.save().await;
                    }
                    Err(e) => {
                        me.update(|r| {
                            (r.view.state, r.view.error, r.view.eta_ms) =
                                (SyncState::Failed, Some(e), None)
                        });
                        me.save().await;
                        return;
                    }
                }
                if from.elapsed() > Duration::from_secs(60) {
                    wait = Duration::from_secs(2);
                }
                tokio::select! { _ = c.cancelled() => return, _ = tokio::time::sleep(wait) => {} }
                wait = (wait * 2).min(Duration::from_secs(60));
            }
        });
    }
    /// Stops and keeps the songs already downloaded.
    pub async fn stop_sync(&self) {
        if let Some(c) = lock(&self.sync.cancel).take() {
            c.cancel();
        }
        self.update(|r| {
            if matches!(r.view.state, SyncState::Running | SyncState::Waiting) {
                (r.view.state, r.view.eta_ms) = (SyncState::Stopped, None);
            }
        });
        self.save().await;
    }
    async fn sync_once(&self) -> SvcResult<()> {
        let Some(rec) = lock(&self.sync.rec).clone() else { return Ok(()) };
        let hosts = self.hosts();
        if hosts.is_empty() {
            return Err(ApiError::new(ErrorCode::WorkerUnavailable, "no compute host"));
        }
        let (mut names, mut away): (HashMap<Id, (String, Host)>, _) = (HashMap::new(), None);
        for r in futures_util::future::join_all(hosts.iter().map(|c| async move {
            let h = Host::of(c).await?;
            let l = h.get::<Vec<SharedPlaylist>>("/playlists").await?;
            Ok::<_, ApiError>((h, l))
        }))
        .await
        {
            match r {
                Ok((h, l)) => names.extend(l.into_iter().map(|l| (l.id, (l.name, h.clone())))),
                Err(e) => away = Some(e),
            }
        }
        let (mut lists, mut all, mut seen) = (vec![], vec![], HashSet::new());
        for id in &rec.view.playlist_ids {
            // It may be on the machine that is unreachable.
            let Some((name, h)) = names.get(id) else {
                return Err(away.unwrap_or_else(|| {
                    ApiError::new(ErrorCode::NotFound, "this playlist is not shared any more")
                }));
            };
            let songs = self.songs(h, id).await?;
            lists.push((
                id.clone(),
                name.clone(),
                songs.iter().map(|s| s.0.id.clone()).collect::<Vec<_>>(),
            ));
            all.extend(
                songs
                    .into_iter()
                    .filter(|s| seen.insert(s.0.id.clone()))
                    .map(|(s, x)| (s, x, h.clone())),
            );
        }
        let mut local: HashMap<Id, Id> =
            all.iter().filter_map(|(s, x, _)| Some((s.id.clone(), x.clone()?))).collect();
        let missing: Vec<(SongRef, Host)> =
            all.iter().filter(|s| s.1.is_none()).map(|s| (s.0.clone(), s.2.clone())).collect();
        let total: f64 = missing.iter().map(|s| s.0.bytes).sum();
        self.update(|r| {
            let v = &mut r.view;
            (v.state, v.error, v.done, v.total) =
                (SyncState::Running, None, local.len() as u32, all.len() as u32);
            (v.bytes_done, v.bytes_total) = (0.0, total);
        });
        self.fill(&lists, &local, &rec.by).await?;
        let (start, mut before, mut failed) = (now_ms(), 0.0, None);
        for (s, h) in missing {
            // When both machines have the same song, fetch it only once.
            let x = s.clone();
            if let Some(id) = self.read(move |c| have(c, &x)).await? {
                before += s.bytes;
                local.insert(s.id.clone(), id);
                self.fill(&lists, &local, &rec.by).await?;
                continue;
            }
            let file = self.dir.join(format!("sync-{}.kara", s.id));
            let first = std::sync::OnceLock::new();
            let got = h
                .download(&format!("/songs/{}/archive", s.id), &file, |a, b| {
                    // Estimate the remaining time from what was actually transferred this time;
                    // resumed parts do not count.
                    let at = *first.get_or_init(|| a as f64);
                    self.update(|r| {
                        r.view.bytes_done = before + s.bytes * a as f64 / b.max(1) as f64;
                        let speed = (r.view.bytes_done - at).max(1.0) / (now_ms() - start).max(1.0);
                        r.view.eta_ms = (now_ms() - start > 3000.0)
                            .then(|| (total - r.view.bytes_done).max(0.0) / speed);
                    });
                })
                .await;
            let one = async {
                got?;
                let out = self
                    .archives
                    .import(file.clone(), vec![], OnDuplicate::Skip, Some(rec.by.clone()))
                    .await;
                client::discard(&file).await;
                let out = out?;
                out.songs.into_iter().next().ok_or_else(|| {
                    out.failed.into_iter().next().map_or_else(
                        || ApiError::new(ErrorCode::NotFound, "the archive is empty"),
                        |f| f.1,
                    )
                })
            }
            .await;
            before += s.bytes;
            match one {
                Ok(id) => {
                    let (root, i) = (self.library(), id.clone());
                    crate::library::reindex(&self.db, &root, &i).await.map_err(|e| e.0)?;
                    let _ = self.events.send(ImportEvent::SongChanged(id.clone()));
                    local.insert(s.id.clone(), id);
                    self.update(|r| {
                        (r.view.done, r.view.bytes_done) = (local.len() as u32, before)
                    });
                    self.fill(&lists, &local, &rec.by).await?;
                    self.save().await;
                }
                Err(e)
                    if temporary(&e)
                        || matches!(e.code, ErrorCode::DiskFull | ErrorCode::Unauthorized) =>
                {
                    return Err(e);
                }
                // A problem with one does not affect the others; report at the end.
                Err(e) => {
                    tracing::warn!("sync {}: {e}", s.title);
                    failed = Some(e);
                }
            }
        }
        self.update(|r| (r.view.error, r.view.bytes_done) = (failed, total));
        Ok(())
    }
    /// Creates a playlist with the same name on this machine and puts in the songs already present,
    /// in the same order as the other side. Songs one added oneself stay at the end.
    async fn fill(
        &self,
        lists: &[(Id, String, Vec<Id>)],
        local: &HashMap<Id, Id>,
        by: &str,
    ) -> SvcResult<()> {
        for (remote, name, songs) in lists {
            let want: Vec<Id> = songs.iter().filter_map(|s| local.get(s).cloned()).collect();
            let known = lock(&self.sync.rec).as_ref().and_then(|r| r.lists.get(remote).cloned());
            let (name, by) = (name.clone(), by.to_string());
            let (id, changed) = self
                .write(move |c| {
                    let id = match known {
                        Some(k)
                            if c.prepare("SELECT 1 FROM playlists WHERE id=?1")?
                                .exists([&k])? =>
                        {
                            k
                        }
                        _ => playlists::create(c, &by, &name, false, false)?,
                    };
                    let l = playlists::get(c, &id)?;
                    let mut at: HashMap<Id, Id> =
                        l.items.into_iter().filter_map(|i| Some((i.song?.id, i.id))).collect();
                    let before = at.len();
                    for s in &want {
                        if !at.contains_key(s) {
                            at.insert(s.clone(), playlists::add_song(c, &id, s, None, &by)?);
                        }
                    }
                    let changed = at.len() != before;
                    if changed {
                        playlists::reorder(
                            c,
                            &id,
                            &want.iter().filter_map(|s| at.remove(s)).collect::<Vec<_>>(),
                        )?;
                    }
                    Ok((id, changed))
                })
                .await?;
            self.update(|r| {
                r.lists.insert(remote.clone(), id.clone());
            });
            if changed {
                let _ = self.events.send(ImportEvent::PlaylistChanged(id));
            }
        }
        Ok(())
    }
}
