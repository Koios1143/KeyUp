//! The side of this machine when songs are stored on another one.
//!
//! All the songs of the song library are listed in this machine's library: ones not downloaded yet
//! have only an index entry (`Song.away`) and are fetched when requested, or all fetched in the
//! background depending on the settings. Songs newly added on this machine are sent there. When the
//! other side is unreachable, downloaded songs can still be sung.
//!
//! When downloading on request, the space taken by downloaded songs can be limited: beyond it, the
//! files of the songs not sung for the longest are removed, and the song returns to the
//! not-downloaded state.
//!
//! Changes made on both sides do not overwrite each other: a song changed on this machine keeps
//! this machine's version; a song deleted from the song library stays on this machine if
//! downloaded.
use super::{
    SongList, SongRef, Stored,
    client::{self, Host, temporary},
    remote::Remote,
    revision,
    sync::have,
};
use crate::{
    error::ApiResult,
    library,
    services::*,
    util::{clean_text, is_color, is_id, now_ms},
};
use kara_core::*;
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

/// How often to check the song library for new songs. Without changes only a revision number is
/// transferred.
const EVERY: Duration = Duration::from_secs(15);
/// During background downloads, check back this often for new songs to send.
const TURN: Duration = Duration::from_secs(30);
const MAX_COVER: usize = 10 << 20;
/// Songs just downloaded or just played are not cleaned up within this period.
const JUST_GOT_MS: f64 = 600_000.0;
const JUST_USED: Duration = Duration::from_secs(3600);
const AWAY: i64 = 0;
const HERE: i64 = 1;
const GONE: i64 = 2;

#[derive(Default)]
pub struct Library {
    view: Mutex<View>,
    /// There is work to do: settings changed, a new song was added, or the user pressed retry.
    pub poke: Notify,
    /// Cancels transfers in progress when the song library is changed or disconnected.
    run: Mutex<CancellationToken>,
    /// The revision of the list received last time.
    known: Mutex<String>,
    /// Songs that were sent and not accepted by the other side; not retried during this run.
    refused: Mutex<HashSet<Id>>,
    /// Only one fetch of the same song at a time.
    busy: Mutex<HashMap<Id, Arc<tokio::sync::Mutex<()>>>>,
    /// Number of downloads users are waiting for. Background downloads give way.
    waiting: std::sync::atomic::AtomicUsize,
    /// The next round should check whether the space limit is exceeded.
    tidy: std::sync::atomic::AtomicBool,
    /// Songs the other side is reprocessing.
    changing: Mutex<HashSet<Id>>,
    /// Songs whose files were played recently, whether or not they are in a room.
    used: Mutex<HashMap<Id, Instant>>,
}
impl Library {
    /// Someone is playing or editing this song.
    pub fn touch(&self, id: &str) {
        let mut g = lock(&self.used);
        g.retain(|_, t| t.elapsed() < JUST_USED);
        g.insert(id.into(), Instant::now());
    }
}
#[derive(Default, Clone)]
struct View {
    online: bool,
    now: Option<LibraryTransfer>,
    error: Option<ApiError>,
}
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn missing() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "the song is not in the library any more")
}

/// The request that fetches a song from the song library to this machine.
pub fn request(song: &str) -> ImportRequest {
    ImportRequest {
        source: ImportSource::Library { song_id: song.into() },
        title: None,
        artist: None,
        lang: None,
        keep_video: None,
        lyrics: None,
        enqueue_room: None,
        playlist_id: None,
        mode: ImportMode::Full,
        temporary: false,
        for_room: false,
        max_minutes: None,
        duration_ms: None,
        shown_title: None,
        keep: None,
        duet: None,
        again: false,
    }
}
/// A song with only an index entry. The content comes from another computer: limit lengths and
/// remove fields that cannot be used directly.
fn stub(mut s: Song) -> Song {
    let short = |t: &mut Option<String>, n: usize| {
        *t = t.take().map(|x| clean_text(&x, n)).filter(|x| !x.is_empty())
    };
    (s.title, s.artist) = (clean_text(&s.title, 300), clean_text(&s.artist, 300));
    for t in [&mut s.title_reading, &mut s.artist_reading, &mut s.album] {
        short(t, 300);
    }
    short(&mut s.musical_key, 20);
    short(&mut s.contour, 64);
    s.tags = s.tags.iter().map(|t| clean_text(t, 40)).filter(|t| !t.is_empty()).take(30).collect();
    s.sections.truncate(200);
    s.color = s.color.filter(|c| is_color(c));
    s.source.url = s.source.url.filter(|u| u.starts_with("https://"));
    s.cover = s.cover.filter(|c| {
        c.path.len() <= 100
            && !c.path.starts_with('.')
            && c.path.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            && [".jpg", ".jpeg", ".png", ".webp"].iter().any(|e| c.path.ends_with(e))
    });
    s.bpm = s.bpm.filter(|b| b.is_finite());
    s.difficulty = s.difficulty.filter(|d| (1.0..=10.0).contains(d));
    s.stems.clear();
    s.video = None;
    // Lyrics and video are available only after downloading.
    s.readiness =
        Readiness { stems: s.readiness.stems, melody: s.readiness.melody, ..Default::default() };
    (s.added_by, s.last_played_at, s.play_count, s.temporary, s.confirmed, s.away) =
        (None, None, 0, false, true, true);
    s
}
struct Known {
    local: Option<Id>,
    state: i64,
    auto: bool,
}
/// Puts the song library's list into the index and returns the songs that changed.
fn merge(c: &Connection, l: SongList) -> ApiResult<Vec<Id>> {
    let Some(songs) = l.songs else { return Ok(vec![]) };
    let mut known: HashMap<Id, Known> = c
        .prepare("SELECT id,local,state,auto FROM library_songs")?
        .query_map([], |r| {
            Ok((r.get(0)?, Known { local: r.get(1)?, state: r.get(2)?, auto: r.get(3)? }))
        })?
        .collect::<Result<_, _>>()?;
    let mut changed = vec![];
    for x in songs.into_iter().filter(|x| is_id(&x.song.id)) {
        let (s, rev) = (stub(x.song), x.rev);
        let sid = s.id.clone();
        let old = known.remove(&sid);
        let mine = |l: &Id| library::get(c, l).map(|s| s.is_some_and(|s| !s.away));
        let kept = match old.as_ref().and_then(|o| o.local.clone()) {
            Some(l) if mine(&l)? => Some(l),
            _ => None,
        };
        let local = match kept.clone() {
            Some(l) => Some(l),
            None => have(c, &SongRef::of(&s))?,
        };
        match local {
            Some(l) => {
                // A song already on this machine is treated as the same version as in the song
                // library.
                let fresh = kept.is_none();
                c.execute("INSERT INTO library_songs(id,local,state,rev,latest,bytes) VALUES(?1,?2,?3,?4,?4,?5) ON CONFLICT(id) DO UPDATE SET local=excluded.local,state=excluded.state,rev=CASE WHEN ?6 THEN excluded.rev ELSE rev END,latest=excluded.latest,bytes=excluded.bytes", params![sid, l, HERE, rev, x.bytes, fresh])?;
                if c.execute("DELETE FROM songs WHERE id=?1 AND away=1", [&sid])? > 0 {
                    changed.push(sid);
                }
            }
            None => {
                // A song that was once on this machine and later deleted should not be downloaded
                // again automatically.
                let auto = old.as_ref().is_none_or(|o| o.auto && o.state != HERE);
                c.execute("INSERT INTO library_songs(id,local,state,rev,latest,bytes,auto) VALUES(?1,NULL,?2,'',?3,?4,?5) ON CONFLICT(id) DO UPDATE SET local=NULL,state=excluded.state,rev='',latest=excluded.latest,bytes=excluded.bytes,auto=excluded.auto", params![sid, AWAY, rev, x.bytes, auto])?;
                // When a song with the same id is still being processed on this machine, do not
                // overwrite it.
                match library::get(c, &sid)? {
                    Some(h)
                        if !h.away
                            || (Song { play_count: 0, last_played_at: None, ..h.clone() }) == s => {
                    }
                    _ => {
                        library::upsert(c, &s)?;
                        changed.push(sid);
                    }
                }
            }
        }
    }
    for (id, k) in known.into_iter().filter(|(id, _)| !l.busy.contains(id)) {
        if k.state == AWAY {
            c.execute("DELETE FROM library_songs WHERE id=?1", [&id])?;
            if c.execute("DELETE FROM songs WHERE id=?1 AND away=1", [&id])? > 0 {
                changed.push(id);
            }
        } else if k.state == HERE {
            c.execute("UPDATE library_songs SET state=?2 WHERE id=?1", params![id, GONE])?;
        }
    }
    Ok(changed)
}
/// Songs this machine has and the song library does not yet.
const UNSENT: &str = "FROM songs WHERE away=0 AND temporary=0 AND confirmed=1 AND json_extract(json,'$.readiness.playable')=1 AND id NOT IN (SELECT local FROM library_songs WHERE local IS NOT NULL)";
/// Songs for which the song library is confirmed to have the same copy. They can be downloaded
/// again after the files on this machine are removed.
const SAME: &str = "state=1 AND local=id AND (got_at>0 OR local_rev<>'' AND local_rev=rev)";

impl Remote {
    pub fn library_host(&self) -> Option<LibraryHost> {
        self.settings().library_host.clone()
    }
    /// Stays consistent with the song library in the background until the server shuts down.
    pub(super) async fn follow_library(self: Arc<Self>) {
        let mut wait = Duration::from_secs(2);
        loop {
            let Some(conf) = self.library_host() else {
                tokio::select! { _ = self.stop.cancelled() => return, _ = self.library.poke.notified() => {} }
                wait = Duration::from_secs(2);
                continue;
            };
            let run = lock(&self.library.run).clone();
            let r = tokio::select! { biased; _ = self.stop.cancelled() => return, _ = run.cancelled() => continue, r = self.keep_up(&conf) => r };
            lock(&self.library.view).now = None;
            let pause = match r {
                Ok(more) => {
                    wait = Duration::from_secs(2);
                    if more {
                        continue;
                    }
                    EVERY
                }
                Err(e) => {
                    // For problems such as a full disk, look again later; the other side still
                    // counts as reachable.
                    let mut v = lock(&self.library.view);
                    v.online = v.online && !temporary(&e) && e.code != ErrorCode::Unauthorized;
                    v.error = Some(e);
                    wait = (wait * 2).min(Duration::from_secs(60));
                    wait
                }
            };
            tokio::select! { _ = self.stop.cancelled() => return, _ = run.cancelled() => {} _ = self.library.poke.notified() => {} _ = tokio::time::sleep(pause) => {} }
        }
    }
    /// Does one round. Returns true when there are still songs to download.
    async fn keep_up(&self, conf: &LibraryHost) -> SvcResult<bool> {
        let start = Instant::now();
        let host = Host::open(&conf.url, &conf.token).await?;
        self.read_list(&host).await?;
        {
            let mut v = lock(&self.library.view);
            (v.online, v.error) = (true, None);
        }
        self.send_new(&host).await?;
        let mut failed: Option<Vec<Id>> = None;
        loop {
            // Songs requested by users are downloaded first.
            while self.library.waiting.load(std::sync::atomic::Ordering::SeqCst) > 0 {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            // It may have been changed to download on request in the meantime.
            let all = self.library_host().is_some_and(|h| h.download == LibraryDownload::All);
            let mut skip: Vec<Id> = failed.clone().unwrap_or_default();
            // Songs being processed for this machine will be sent when done anyway.
            skip.extend(self.expected());
            let next: Option<(Id, bool)> = self.read(move |c| {
                let v: Vec<(Id, i64)> = c.prepare("SELECT id,state FROM library_songs WHERE (state=1 AND rev<>latest) OR (state=0 AND auto=1 AND ?1) ORDER BY state DESC, id")?.query_map([all], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
                Ok(v.into_iter().find(|x| !skip.contains(&x.0)).map(|x| (x.0, x.1 == HERE)))
            }).await?;
            let Some((id, update)) = next else { break };
            let r = if update {
                self.refresh_song(&host, &id).await
            } else {
                self.take(&host, &id, None, |_| {}).await.map(drop)
            };
            match r {
                Ok(()) => {}
                Err(e)
                    if temporary(&e)
                        || matches!(e.code, ErrorCode::DiskFull | ErrorCode::Unauthorized) =>
                {
                    return Err(e);
                }
                // Being sung; swap in the next round.
                Err(e) if e.code == ErrorCode::Conflict => {
                    failed.get_or_insert_with(Vec::new).push(id)
                }
                // A problem with one does not affect the others.
                Err(e) => {
                    tracing::warn!("library song {id}: {e}");
                    lock(&self.library.view).error = Some(e);
                    failed.get_or_insert_with(Vec::new).push(id);
                }
            }
            if start.elapsed() > TURN {
                return Ok(failed.is_none());
            }
        }
        // The list was just updated, so the other side is reachable now.
        if self.library.tidy.swap(false, std::sync::atomic::Ordering::SeqCst) {
            self.tidy(&host).await.inspect_err(|_| {
                self.library.tidy.store(true, std::sync::atomic::Ordering::SeqCst)
            })?;
        }
        Ok(false)
    }
    /// Check the space limit when there is a chance.
    pub(super) fn tidy_soon(&self) {
        if self.library_host().is_some() {
            self.library.tidy.store(true, std::sync::atomic::Ordering::SeqCst);
            self.library.poke.notify_one();
        }
    }
    /// When downloaded songs exceed the limit, removes files starting from those not sung for the
    /// longest; never-sung ones go by download time.
    async fn tidy(&self, host: &Host) -> SvcResult<()> {
        let Some(gb) = self
            .library_host()
            .filter(|h| h.download == LibraryDownload::OnDemand)
            .and_then(|h| h.keep_gb)
        else {
            return Ok(());
        };
        let limit = f64::from(gb) * 1e9;
        let (mut used, list): (f64, Vec<(Id, String, f64)>) = self.read(move |c| {
            let used = c.query_row(&format!("SELECT COALESCE(SUM(bytes),0) FROM library_songs WHERE {SAME}"), [], |r| r.get(0))?;
            if used <= limit { return Ok((used, vec![])); }
            let list = c.prepare(&format!("SELECT l.id,l.local_rev,l.bytes FROM (SELECT * FROM library_songs WHERE {SAME} AND rev=latest AND got_at<?1) l JOIN songs s ON s.id=l.id
                WHERE s.away=0 AND s.temporary=0 AND s.confirmed=1 ORDER BY COALESCE(s.last_played_at,CASE WHEN l.got_at>0 THEN l.got_at ELSE s.added_at END),l.id"))?
                .query_map([now_ms() - JUST_GOT_MS], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
            Ok((used, list))
        }).await?;
        let mut n = 0;
        for (id, rev, bytes) in list {
            if used <= limit {
                break;
            }
            let one = lock(&self.library.busy).entry(id.clone()).or_default().clone();
            let _one = one.lock().await;
            // Keep the ones changed on this machine.
            if self.needed(&id).await || self.local_rev(&id).ok().as_ref() != Some(&rev) {
                continue;
            }
            // Look again before deleting: if the list changed, wait for the next round, in case the
            // other side has just deleted the same song.
            let known = lock(&self.library.known).clone();
            if host.get::<SongList>(&format!("/songs?known={known}")).await?.songs.is_some() {
                self.tidy_soon();
                break;
            }
            match self.put_away(&id).await {
                Ok(true) => {
                    used -= bytes;
                    n += 1;
                }
                Ok(false) => {}
                Err(e) => tracing::warn!("clean up {id}: {e}"),
            }
        }
        if n > 0 {
            tracing::info!("removed the files of {n} songs that are in the library");
        }
        Ok(())
    }
    /// Still in use, or with unfinished business.
    async fn needed(&self, id: &str) -> bool {
        self.queued(id)
            || self.on_air(id)
            || lock(&self.library.changing).contains(id)
            || lock(&self.library.used).get(id).is_some_and(|t| t.elapsed() < JUST_USED)
            || self.jobs().await.iter().any(|j| {
                (active(j) || j.review.is_some() || j.needs_info.is_some())
                    && (j.song_id.as_deref() == Some(id) || j.library_song.as_deref() == Some(id))
            })
    }
    /// In the queue of any room, or just sung. When not known yet, treated as true.
    fn queued(&self, id: &str) -> bool {
        self.in_rooms.get().is_none_or(|f| f(id))
    }
    /// Removes the files from this machine; the song returns to the not-downloaded state. Play
    /// counts, favorites and playlists are untouched.
    async fn put_away(&self, id: &str) -> SvcResult<bool> {
        let i = id.to_string();
        let Some((song, rev, got)) = self
            .read(move |c| {
                Ok(library::get(c, &i)?
                    .zip(
                        c.query_row(
                            "SELECT latest,got_at FROM library_songs WHERE id=?1",
                            [&i],
                            |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)),
                        )
                        .optional()?,
                    )
                    .map(|(s, (r, g))| (s, r, g)))
            })
            .await?
        else {
            return Ok(false);
        };
        let dir = library::dir(&self.library(), id).map_err(|e| e.0)?;
        // The cover stays on this machine, so the list is still complete when disconnected later.
        if let Some(c) = &song.cover
            && let Some(to) = self.cover_path(id, &rev, &c.path)
            && !to.is_file()
        {
            let _ = tokio::fs::create_dir_all(to.parent().unwrap_or(&self.dir)).await;
            let _ = tokio::fs::copy(dir.join(&c.path), &to).await;
        }
        let row = move |c: &Connection, s: &Song| -> ApiResult<bool> {
            if c.execute("UPDATE library_songs SET local=NULL,state=0,rev='',local_rev='',got_at=0,auto=1 WHERE id=?1 AND state=1 AND rev=latest", [&s.id])? == 0 { return Ok(false); }
            library::upsert(c, s)?;
            Ok(true)
        };
        let away = stub(song);
        let s = away.clone();
        if !self.write(move |c| row(c, &s)).await? {
            return Ok(false);
        }
        // Keep a song that was requested at just this moment.
        let gone = if self.queued(id) {
            Err(None)
        } else {
            match self.inner.delete_song(id).await {
                Some(r) => r,
                None => {
                    let (root, i) = (self.library(), id.to_string());
                    tokio::task::spawn_blocking(move || library::drop_folder(&root, &i))
                        .await
                        .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))
                        .and_then(|r| r.map_err(|e| e.0))
                }
            }
            .map_err(Some)
        };
        if let Err(e) = gone
            && dir.join("song.json").is_file()
        {
            library::reindex(&self.db, &self.library(), id).await.map_err(|e| e.0)?;
            let (i, mine) = (id.to_string(), self.local_rev(id)?);
            self.write(move |c| Ok(c.execute("UPDATE library_songs SET local=id,state=1,rev=latest,local_rev=?2,got_at=?3 WHERE id=?1", params![i, mine, got])?)).await?;
            return e.map_or(Ok(false), Err);
        }
        self.write(move |c| {
            if library::get(c, &away.id)?.is_none_or(|s| !s.away) {
                library::upsert(c, &away)
            } else {
                Ok(())
            }
        })
        .await?;
        let _ = self.events.send(ImportEvent::SongChanged(id.into()));
        Ok(true)
    }
    fn cover_path(&self, id: &str, rev: &str, file: &str) -> Option<PathBuf> {
        is_id(rev).then(|| {
            self.dir
                .join("covers")
                .join(format!("{id}-{rev}.{}", file.rsplit('.').next().unwrap_or("jpg")))
        })
    }
    async fn read_list(&self, host: &Host) -> SvcResult<()> {
        let known = lock(&self.library.known).clone();
        let l: SongList = host
            .get(&format!("/songs?known={}", if is_id(&known) { known.as_str() } else { "" }))
            .await?;
        let rev = l.rev.clone();
        if l.songs.is_some() {
            *lock(&self.library.changing) = l.busy.iter().cloned().collect();
        }
        let changed = self.write(move |c| merge(c, l)).await?;
        *lock(&self.library.known) = rev;
        self.announce(changed);
        self.note_revisions().await
    }
    /// For songs already on this machine, record the current revision, so that later changes on
    /// this machine can be detected.
    async fn note_revisions(&self) -> SvcResult<()> {
        let list: Vec<(Id, Id)> = self
            .read(|c| {
                Ok(c.prepare("SELECT id,local FROM library_songs WHERE state=1 AND local_rev=''")?
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<_, _>>()?)
            })
            .await?;
        if list.is_empty() {
            return Ok(());
        }
        let root = self.library();
        let revs = tokio::task::spawn_blocking(move || {
            list.into_iter()
                .filter_map(|(id, l)| {
                    Some((id, library::dir(&root, &l).and_then(|d| revision(&d)).ok()?))
                })
                .collect::<Vec<_>>()
        })
        .await
        .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?;
        self.write(move |c| {
            for (id, r) in revs {
                c.execute("UPDATE library_songs SET local_rev=?2 WHERE id=?1", [id, r])?;
            }
            Ok(())
        })
        .await
    }
    /// Notifies the screens. The first connection may bring over a thousand songs; sending them in
    /// batches avoids blocking other messages.
    fn announce(&self, ids: Vec<Id>) {
        let (events, stop) = (self.events.clone(), self.stop.clone());
        tokio::spawn(async move {
            for (n, id) in ids.into_iter().enumerate() {
                if stop.is_cancelled() {
                    return;
                }
                let _ = events.send(ImportEvent::SongChanged(id));
                if n % 20 == 19 {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        });
    }
    fn moving(&self, title: &str, upload: bool, progress: f32) {
        lock(&self.library.view).now =
            Some(LibraryTransfer { title: title.into(), upload, progress });
    }

    /// Sends songs newly added on this machine to the song library.
    async fn send_new(&self, host: &Host) -> SvcResult<()> {
        let since = self.library_host().map_or(f64::MAX, |h| h.since);
        let work: HashSet<Id> =
            self.jobs().await.into_iter().filter(active).filter_map(|j| j.song_id).collect();
        let list: Vec<(Id, String, String)> = self.read(move |c| Ok(c.prepare(&format!("SELECT id,json_extract(json,'$.title'),json_extract(json,'$.artist') {UNSENT} AND added_at>=?1 ORDER BY added_at"))?.query_map([since], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?)).await?;
        for (id, title, artist) in list {
            if work.contains(&id) || lock(&self.library.refused).contains(&id) {
                continue;
            }
            self.moving(&title, true, 0.0);
            let sent: SvcResult<()> = async {
                let mine = self.local_rev(&id)?;
                // A song the song library host processed for this machine is already there; only
                // the check is missing.
                if let Some(there) = self.made_there(&id) {
                    match host
                        .post::<Stored>(
                            &format!("/songs/{there}/confirm"),
                            &serde_json::json!({ "title": title, "artist": artist }),
                        )
                        .await
                    {
                        Ok(r) => return self.stored(&id, r, mine).await,
                        Err(e) if e.code == ErrorCode::NotFound => {}
                        Err(e) => return Err(e),
                    }
                }
                let d = self
                    .archives
                    .export(
                        ExportOptions {
                            song_ids: vec![id.clone()],
                            playlist_id: None,
                            video: true,
                            original: true,
                        },
                        None,
                    )
                    .await?;
                if let Some((_, e)) = d.skipped.first() {
                    return Err(e.clone());
                }
                let up = host.send_archive(&d, |p| self.moving(&title, true, p)).await?;
                let r: Stored =
                    host.post("/songs", &serde_json::json!({ "upload_id": up })).await?;
                self.stored(&id, r, mine).await
            }
            .await;
            lock(&self.library.view).now = None;
            match sent {
                Ok(_) => tracing::info!(song = %id, "stored in the library"),
                Err(e)
                    if temporary(&e)
                        || matches!(e.code, ErrorCode::Unauthorized | ErrorCode::DiskFull) =>
                {
                    return Err(e);
                }
                Err(e) => {
                    tracing::warn!("store {id} in the library: {e}");
                    lock(&self.library.refused).insert(id);
                    lock(&self.library.view).error = Some(e);
                }
            }
        }
        Ok(())
    }
    /// Records the id of this machine's song in the song library.
    async fn stored(&self, id: &str, r: Stored, mine: String) -> SvcResult<()> {
        if !is_id(&r.id) {
            return Err(ApiError::new(ErrorCode::Offline, "unexpected answer"));
        }
        let local = id.to_string();
        // That machine may already have another copy under the same name; only the same revision
        // counts as the same copy.
        let got = if r.id == id && r.rev == mine { now_ms() } else { 0.0 };
        self.write(move |c| Ok(c.execute("INSERT INTO library_songs(id,local,state,rev,latest,local_rev,got_at) VALUES(?1,?2,1,?3,?3,?4,?5) ON CONFLICT(id) DO UPDATE SET local=excluded.local,state=1,rev=excluded.rev,latest=excluded.latest,local_rev=excluded.local_rev,got_at=excluded.got_at", params![r.id, local, r.rev, mine, got])?)).await.map(drop)
    }
    fn local_rev(&self, id: &str) -> SvcResult<String> {
        library::dir(&self.library(), id).and_then(|d| revision(&d)).map_err(|e| e.0)
    }

    /// Fetches a song to this machine; returns directly if already here.
    pub(super) async fn take(
        &self,
        host: &Host,
        id: &str,
        by: Option<Id>,
        progress: impl Fn(f32),
    ) -> SvcResult<Id> {
        let one = lock(&self.library.busy).entry(id.into()).or_default().clone();
        let _one = one.lock().await;
        let i = id.to_string();
        let (local, title, added) = self
            .read(move |c| {
                let local: Option<Option<Id>> = c
                    .query_row("SELECT local FROM library_songs WHERE id=?1", [&i], |r| r.get(0))
                    .optional()?;
                let s = library::get(c, &i)?;
                Ok((
                    local,
                    s.as_ref().map(|s| s.title.clone()).unwrap_or_default(),
                    s.map(|s| s.added_at),
                ))
            })
            .await?;
        match local {
            None => return Err(missing()),
            Some(Some(l)) => return Ok(l),
            Some(None) => {}
        }
        let song = self.bring(host, id, &title, by, OnDuplicate::Skip, progress).await?;
        // "Recently added" follows the order of the song library, not the order of downloading.
        if let Some(at) = added {
            self.edit(&song, move |s| s.added_at = at).await?;
        }
        self.settle(id, &song).await?;
        Ok(song)
    }
    /// Downloads and puts into the library folder.
    async fn bring(
        &self,
        host: &Host,
        id: &str,
        title: &str,
        by: Option<Id>,
        dup: OnDuplicate,
        progress: impl Fn(f32),
    ) -> SvcResult<Id> {
        let file = self.dir.join(format!("library-{id}.kara"));
        self.moving(title, false, 0.0);
        let got = host
            .download(&format!("/songs/{id}/archive"), &file, |a, b| {
                let p = a as f32 / b.max(1) as f32;
                self.moving(title, false, p);
                progress(p);
            })
            .await;
        lock(&self.library.view).now = None;
        got.map_err(|e| if e.code == ErrorCode::NotFound { missing() } else { e })?;
        let out = self.archives.import(file.clone(), vec![], dup, by).await;
        client::discard(&file).await;
        let out = out?;
        out.songs.into_iter().next().ok_or_else(|| {
            out.failed
                .into_iter()
                .next()
                .map_or_else(|| ApiError::new(ErrorCode::NotFound, "the archive is empty"), |f| f.1)
        })
    }
    /// Records that the song is now on this machine and notifies the screens.
    async fn settle(&self, id: &str, local: &str) -> SvcResult<()> {
        let rev = self.local_rev(local)?;
        library::reindex(&self.db, &self.library(), local).await.map_err(|e| e.0)?;
        let (there, l) = (id.to_string(), local.to_string());
        let old = self.write(move |c| {
            c.execute("UPDATE library_songs SET local=?2,state=1,rev=latest,local_rev=?3,auto=1,got_at=?4 WHERE id=?1", params![there, l, rev, now_ms()])?;
            Ok(if there != l && c.execute("DELETE FROM songs WHERE id=?1 AND away=1", [&there])? > 0 { Some(there) } else { None })
        }).await?;
        for i in old.into_iter().chain([local.to_string()]) {
            let _ = self.events.send(ImportEvent::SongChanged(i));
        }
        Ok(())
    }
    /// The song library's version has changed. Do not overwrite one changed on this machine; wait
    /// for one being sung to finish.
    async fn refresh_song(&self, host: &Host, id: &str) -> SvcResult<()> {
        let i = id.to_string();
        let Some((local, was, title)) = self.read(move |c| Ok(c.query_row("SELECT l.local,l.local_rev,json_extract(s.json,'$.title') FROM library_songs l JOIN songs s ON s.id=l.local WHERE l.id=?1", [&i], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))).optional()?)).await? else { return Ok(()) };
        if self.on_air(&local) {
            return Err(ApiError::new(ErrorCode::Conflict, "the song is being sung"));
        }
        if was != self.local_rev(&local)? {
            tracing::info!(song = %local, "changed on both computers, keeping the one here");
            let i = id.to_string();
            return self
                .write(move |c| {
                    Ok(c.execute("UPDATE library_songs SET rev=latest,got_at=0 WHERE id=?1", [i])?)
                })
                .await
                .map(drop);
        }
        let new = self.bring(host, id, &title, None, OnDuplicate::Replace, |_| {}).await?;
        self.settle(id, &new).await
    }

    /// A song the user wants to sing: carry on until done, with progress written on the job.
    pub(super) async fn fetch(&self, job: &str, song: &str, by: Option<Id>) -> SvcResult<()> {
        let conf = self
            .library_host()
            .ok_or_else(|| ApiError::new(ErrorCode::WorkerUnavailable, "no library host"))?;
        struct Turn<'a>(&'a std::sync::atomic::AtomicUsize);
        impl Drop for Turn<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
        self.library.waiting.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let _turn = Turn(&self.library.waiting);
        self.change(
            job,
            |r| {
                (r.job.host, r.job.error, r.job.state) =
                    (Some(conf.name.clone()), None, JobState::Running);
            },
            true,
        )
        .await;
        let host = Host::open(&conf.url, &conf.token).await?;
        let id = self.take(&host, song, by, |p| self.quiet(job, |j| j.progress = p * 0.97)).await?;
        self.tidy_soon();
        self.change(
            job,
            |r| {
                let j = &mut r.job;
                (j.song_id, j.state, j.progress, j.finished_at, j.error) =
                    (Some(id), JobState::Done, 1.0, Some(now_ms()), None);
            },
            true,
        )
        .await;
        Ok(())
    }
    /// The song with this URL is already in the song library.
    pub(super) async fn away_by_url(&self, url: &str) -> Option<Id> {
        self.library_host()?;
        let u = url.to_string();
        self.read(move |c| Ok(c.query_row("SELECT id FROM songs WHERE away=1 AND json_extract(json,'$.source.url')=?1 LIMIT 1", [u], |r| r.get(0)).optional()?)).await.ok().flatten()
    }
    /// Fetches the cover once and keeps it on this machine, then reads it directly.
    pub async fn away_cover(&self, id: &str) -> SvcResult<PathBuf> {
        let i = id.to_string();
        let (song, rev) = self
            .read(move |c| {
                Ok((
                    library::get(c, &i)?.filter(|s| s.away),
                    c.query_row("SELECT latest FROM library_songs WHERE id=?1", [&i], |r| {
                        r.get::<_, String>(0)
                    })
                    .optional()?,
                ))
            })
            .await?;
        let (Some(cover), Some(rev)) = (song.and_then(|s| s.cover), rev.filter(|r| is_id(r)))
        else {
            return Err(ApiError::new(ErrorCode::NotFound, "file"));
        };
        let to = self.cover_path(id, &rev, &cover.path).ok_or_else(missing)?;
        if to.is_file() {
            return Ok(to);
        }
        let conf = self.library_host().ok_or_else(missing)?;
        let b = Host::open(&conf.url, &conf.token)
            .await?
            .bytes(&format!("/songs/{id}/cover"), MAX_COVER)
            .await?;
        let t = to.clone();
        tokio::task::spawn_blocking(move || {
            if let Some(d) = t.parent() {
                std::fs::create_dir_all(d)?;
            }
            crate::util::write_atomic(&t, &b)
        })
        .await
        .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?
        .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?;
        Ok(to)
    }

    /// The status for the settings screen.
    pub async fn library_view(&self) -> SvcResult<Option<ComputeLibrary>> {
        let Some(conf) = self.library_host() else { return Ok(None) };
        let v = lock(&self.library.view).clone();
        let since = conf.since;
        self.read(move |c| {
            let (total, here): (u32, u32) = c.query_row(
                "SELECT COUNT(*),COALESCE(SUM(state=1),0) FROM library_songs WHERE state<2",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let missing_bytes = c.query_row(
                "SELECT COALESCE(SUM(bytes),0) FROM library_songs WHERE state=0",
                [],
                |r| r.get(0),
            )?;
            let used_bytes = c.query_row(
                &format!("SELECT COALESCE(SUM(bytes),0) FROM library_songs WHERE {SAME}"),
                [],
                |r| r.get(0),
            )?;
            let (to_send, older): (u32, u32) = c.query_row(
                &format!(
                    "SELECT COALESCE(SUM(added_at>=?1),0),COALESCE(SUM(added_at<?1),0) {UNSENT}"
                ),
                [since],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            Ok(Some(ComputeLibrary {
                online: v.online,
                name: conf.name,
                total,
                here,
                to_send,
                older,
                missing_bytes,
                used_bytes,
                now: v.now,
                error: v.error,
            }))
        })
        .await
    }
    /// Refreshes the song library's list.
    pub fn list_again(&self) {
        if self.library_host().is_some() {
            lock(&self.library.known).clear();
            self.library.poke.notify_one();
        }
    }
    /// The user pressed retry: ones not accepted before are sent again too.
    pub fn retry_library(&self) {
        lock(&self.library.refused).clear();
        self.library.poke.notify_one();
    }
    /// The song library was changed or disconnected. Songs with only an index entry are removed
    /// from the library; downloaded ones stay.
    pub(super) async fn library_changed(&self, same_place: bool) {
        if !same_place {
            std::mem::take(&mut *lock(&self.library.run)).cancel();
            *lock(&self.library.view) = View::default();
            lock(&self.library.known).clear();
            lock(&self.library.refused).clear();
            lock(&self.library.changing).clear();
            let ids = self
                .write(|c| {
                    let ids: Vec<Id> = c
                        .prepare("SELECT id FROM songs WHERE away=1")?
                        .query_map([], |r| r.get(0))?
                        .collect::<Result<_, _>>()?;
                    c.execute("DELETE FROM songs WHERE away=1", [])?;
                    c.execute("DELETE FROM library_songs", [])?;
                    Ok(ids)
                })
                .await;
            match ids {
                Ok(v) => self.announce(v),
                Err(e) => tracing::error!("library: {e}"),
            }
            let _ = tokio::fs::remove_dir_all(self.dir.join("covers")).await;
            self.drop_jobs(
                |r| matches!(r.source, ImportSource::Library { .. }),
                "the library was disconnected",
            )
            .await;
        }
        self.tidy_soon();
        self.library.poke.notify_one();
    }
}
/// After this machine's files are deleted, the song is still in the song library: it stays on the
/// list and will be downloaded again when requested.
pub fn still_there(c: &Connection, id: &str) -> ApiResult<bool> {
    Ok(c.prepare_cached("SELECT 1 FROM library_songs WHERE local=?1 AND state=1")?.exists([id])?)
}
