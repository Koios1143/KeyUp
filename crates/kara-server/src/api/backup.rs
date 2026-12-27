//! Backup and restore endpoints. The format, checks and applying are in `crate::backup`.
use super::{
    Body,
    uploads::{STALL, Space, too_large},
};
use crate::{
    backup::{self, AccountInfo, Applied, Copy, Counts, Effect, Mode, Plan, Swap, Take, What},
    error::{ApiResult, AppError},
    profiles,
    security::Auth,
    settings,
    state::AppState,
    util::{new_id, now_ms},
};
use axum::{
    Json,
    body::Body as Raw,
    extract::{Path, State as Of},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use kara_core::*;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::io::AsyncWriteExt;

/// How long to wait for the owner's confirmation after uploading.
const WAIT: Duration = Duration::from_secs(3600);
const MAX_WAITING: usize = 3;
/// A file or folder that is deleted on leaving.
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = if self.0.is_dir() {
            std::fs::remove_dir_all(&self.0)
        } else {
            std::fs::remove_file(&self.0)
        };
    }
}
struct Uploaded {
    by: Id,
    file: Temp,
    at: Instant,
}
#[derive(Default)]
pub struct State {
    /** Only one restore or preview at a time. */
    busy: tokio::sync::Mutex<()>,
    waiting: Mutex<HashMap<Id, Uploaded>>,
}
impl State {
    fn list(&self) -> std::sync::MutexGuard<'_, HashMap<Id, Uploaded>> {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Discards the oldest when expired or too many.
    fn tidy(&self, most: usize) {
        let mut g = self.list();
        g.retain(|_, u| u.at.elapsed() < WAIT);
        while g.len() > most
            && let Some(k) = g.iter().min_by_key(|x| x.1.at).map(|x| x.0.clone())
        {
            g.remove(&k);
        }
    }
}

fn owner<'a>(app: &AppState, auth: &'a Auth, what: &str, times: u32) -> ApiResult<&'a Profile> {
    let me = auth.owner()?;
    auth.person()?;
    app.limiter.check(&format!("backup:{what}:{}", me.id), times, 600.0)?;
    Ok(me)
}
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(AppError::internal)?
}
fn room(app: &AppState, need: u64) -> ApiResult<()> {
    if (app.cfg.disk_free)(&app.cfg.data_dir).is_some_and(|f| f < need + backup::SPARE) {
        Err(AppError::new(ErrorCode::DiskFull, "not enough disk space"))
    } else {
        Ok(())
    }
}

/// Download. Written to a temporary file first: the content is from a single point in time, and a
/// slow download does not keep the database occupied.
pub async fn download(Of(app): Of<AppState>, auth: Auth) -> ApiResult<Response> {
    owner(&app, &auth, "download", 20)?;
    room(&app, 0)?;
    // Effects and volumes adjusted while singing that have not been saved yet.
    app.save_voices().await;
    if let Ok(_g) = app.settings_lock.try_lock() {
        app.save_mics();
    }
    let a = app.clone();
    let (f, bytes) = blocking(move || {
        let tmp = Temp(backup::temp(&a.cfg.data_dir));
        let set = a.settings();
        a.db.read_sync(|c| {
            let t = c.unchecked_transaction()?;
            backup::write(&t, &a.cfg.data_dir, &set, &tmp.0, What { private: false, traces: true })
        })?;
        let f = std::fs::File::open(&tmp.0)?;
        let n = f.metadata()?.len();
        // It can be deleted while open; the system reclaims the space once it has been read or the
        // connection drops.
        drop(tmp);
        Ok((f, n))
    })
    .await?;
    let name = format!(
        "attachment; filename=\"{PRODUCT_NAME}-backup-{}.{}\"",
        chrono::Local::now().format("%Y-%m-%d"),
        backup::EXTENSION
    );
    let body = Raw::from_stream(tokio_util::io::ReaderStream::with_capacity(
        tokio::fs::File::from_std(f),
        64 * 1024,
    ));
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_LENGTH, bytes.to_string()),
            (header::CONTENT_DISPOSITION, name),
        ],
        body,
    )
        .into_response())
}
pub async fn copies(Of(app): Of<AppState>, auth: Auth) -> ApiResult<Json<Vec<Copy>>> {
    auth.owner()?;
    Ok(Json(blocking(move || Ok(backup::copies(&app.cfg.data_dir))).await?))
}

#[derive(serde::Serialize)]
pub struct Changed {
    /** Also applies on another computer. */
    party: Vec<String>,
    /** Belongs to this computer, not restored by default. */
    machine: Vec<String>,
}
#[derive(serde::Serialize)]
pub struct Preview {
    id: Id,
    created_at: f64,
    app_version: String,
    private: bool,
    counts: Counts,
    accounts: Vec<AccountInfo>,
    you: Option<Id>,
    replace: Effect,
    merge: Effect,
    settings: Changed,
}

pub async fn upload(
    Of(app): Of<AppState>,
    auth: Auth,
    headers: HeaderMap,
    body: Raw,
) -> ApiResult<(StatusCode, Json<Preview>)> {
    let me = owner(&app, &auth, "preview", 30)?.clone();
    let told = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if told.is_some_and(|n| n > backup::MAX_FILE) {
        return Err(too_large());
    }
    room(&app, told.unwrap_or(0))?;
    app.backups.tidy(MAX_WAITING - 1);
    let tmp = Temp(backup::temp(&app.cfg.data_dir));
    if let Some(d) = tmp.0.parent() {
        tokio::fs::create_dir_all(d).await?;
    }
    let mut f = tokio::fs::File::create(&tmp.0).await?;
    let (mut n, mut s, mut space) = (0u64, body.into_data_stream(), Space::new(&app));
    while let Some(chunk) = tokio::time::timeout(STALL, s.next())
        .await
        .map_err(|_| AppError::invalid("upload stalled"))?
    {
        let chunk = chunk.map_err(|_| AppError::invalid("upload interrupted"))?;
        space.check(n)?;
        n += chunk.len() as u64;
        if n > backup::MAX_FILE {
            return Err(too_large());
        }
        f.write_all(&chunk).await?;
    }
    if n == 0 {
        return Err(AppError::invalid("file is empty"));
    }
    f.flush().await?;
    drop(f);
    let id = new_id();
    let p = look(&app, &me, id.clone(), tmp.0.clone(), false, auth.peer.local).await?;
    // Kept only after passing the checks, pending the owner's confirmation.
    app.backups.list().insert(id, Uploaded { by: me.id, file: tmp, at: Instant::now() });
    app.backups.tidy(MAX_WAITING);
    Ok((StatusCode::CREATED, Json(p)))
}
/// Ones you uploaded yourself, or ones left on this computer. The latter were written by this
/// computer and can be trusted.
fn find(app: &AppState, me: &str, id: &str) -> ApiResult<(PathBuf, bool)> {
    if let Some(p) = backup::copy_path(&app.cfg.data_dir, id) {
        return Ok((p, true));
    }
    app.backups.tidy(MAX_WAITING);
    app.backups
        .list()
        .get(id)
        .filter(|u| u.by == me)
        .map(|u| (u.file.0.clone(), false))
        .ok_or_else(|| AppError::not_found("backup"))
}
pub async fn preview(
    Of(app): Of<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Preview>> {
    let me = owner(&app, &auth, "preview", 30)?;
    let (path, trusted) = find(&app, &me.id, &id)?;
    Ok(Json(look(&app, me, id, path, trusted, auth.peer.local).await?))
}
async fn look(
    app: &AppState,
    me: &Profile,
    id: Id,
    path: PathBuf,
    trusted: bool,
    here: bool,
) -> ApiResult<Preview> {
    let (a, me) = (app.clone(), me.id.clone());
    let work = app.tasks.spawn(async move {
        let _one = a.backups.busy.lock().await;
        let (b, set) = (a.clone(), a.settings());
        blocking(move || {
            let s = backup::scan(&path, trusted, None)?;
            let take = |machine: bool| Take { portable: !machine, machine, network: here };
            let settings = Changed {
                party: backup::new_settings(&set, &s, take(false))?.1,
                machine: backup::new_settings(&set, &s, take(true))?.1,
            };
            // Actually apply it once and roll back, rather than estimating separately.
            b.db.write_sync(|c| {
                let you = backup::who_am_i(c, &s, &me, None)?;
                let accounts = backup::accounts(c, &s)?;
                let attempt = |mode| -> ApiResult<Effect> {
                    c.execute_batch("SAVEPOINT attempt")?;
                    let r = backup::apply(
                        c,
                        &Plan {
                            file: &path,
                            scan: &s,
                            mode,
                            me: &me,
                            you: you.clone(),
                            trusted,
                            data: &b.cfg.data_dir,
                        },
                    )?;
                    c.execute_batch("ROLLBACK TO attempt; RELEASE attempt")?;
                    Ok(r.effect)
                };
                let (replace, merge) = (attempt(Mode::Replace)?, attempt(Mode::Merge)?);
                Ok(Preview {
                    id,
                    created_at: s.header.created_at,
                    app_version: s.header.app.chars().take(40).collect(),
                    private: s.header.private && trusted,
                    counts: s.counts.clone(),
                    accounts,
                    you,
                    replace,
                    merge,
                    settings,
                })
            })
        })
        .await
    });
    work.await.map_err(AppError::internal)?
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Restore {
    id: Id,
    mode: Mode,
    settings: Option<bool>,
    #[serde(default)]
    machine_settings: bool,
    /**
     * When the field is absent, the suggestion of the preview is used; null means none of them is
     * me.
     */
    #[serde(default, deserialize_with = "given")]
    you: Option<Option<Id>>,
    pin: Option<String>,
}
fn given<'d, D: serde::Deserializer<'d>>(d: D) -> Result<Option<Option<Id>>, D::Error> {
    serde::Deserialize::deserialize(d).map(Some)
}
#[derive(serde::Serialize)]
pub struct Restored {
    effect: Effect,
    /** Settings that change. */
    settings: Vec<String>,
    /** The copy that can be undone to. */
    undo: Option<Copy>,
}

/// Confirm the person's identity once more before replacing everyone's data. The quota for wrong
/// guesses is the same as for signing in.
async fn confirm(app: &AppState, me: &str, pin: Option<String>) -> ApiResult<()> {
    let id = me.to_string();
    let Some(h) = app.db.read(move |c| profiles::pin_hash(c, &id)).await? else { return Ok(()) };
    let Some(pin) = pin.filter(|p| !p.is_empty()) else {
        return Err(AppError::invalid("pin required"));
    };
    let key = format!("pin:{me}:backup");
    app.limiter.attempt(&key)?;
    if !blocking(move || Ok(profiles::check_pin(&h, &pin))).await? {
        return Err(AppError::forbidden("wrong pin"));
    }
    app.limiter.succeed(&key);
    Ok(())
}
pub async fn restore(
    Of(app): Of<AppState>,
    auth: Auth,
    Body(b): Body<Restore>,
) -> ApiResult<Json<Restored>> {
    let me = owner(&app, &auth, "restore", 20)?.id.clone();
    let (path, trusted) = find(&app, &me, &b.id)?;
    confirm(&app, &me, b.pin).await?;
    let take = Take {
        portable: b.settings.unwrap_or(b.mode == Mode::Replace),
        machine: b.machine_settings,
        network: auth.peer.local,
    };
    let done = run(&app, Job { path, trusted, mode: b.mode, me, you: b.you, take }).await?;
    app.backups.list().remove(&b.id);
    Ok(Json(done))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Undo {
    pin: Option<String>,
}
/// Undo also keeps a copy first, so pressing it again redoes.
pub async fn undo(
    Of(app): Of<AppState>,
    auth: Auth,
    Body(b): Body<Undo>,
) -> ApiResult<Json<Restored>> {
    let me = owner(&app, &auth, "restore", 20)?.id.clone();
    let last = backup::copies(&app.cfg.data_dir)
        .into_iter()
        .find(|x| x.kind == backup::CopyKind::BeforeRestore)
        .ok_or_else(|| AppError::not_found("backup"))?;
    confirm(&app, &me, b.pin).await?;
    let (path, trusted) = find(&app, &me, &last.id)?;
    let take = Take { portable: true, machine: true, network: auth.peer.local };
    Ok(Json(run(&app, Job { path, trusted, mode: Mode::Replace, me, you: None, take }).await?))
}

struct Job {
    path: PathBuf,
    trusted: bool,
    mode: Mode,
    me: Id,
    you: Option<Option<Id>>,
    take: Take,
}
/// It finishes even if the page is closed midway and never stops halfway.
async fn run(app: &AppState, j: Job) -> ApiResult<Restored> {
    let a = app.clone();
    app.tasks.spawn(async move { work(&a, j).await }).await.map_err(AppError::internal)?
}
async fn work(app: &AppState, j: Job) -> ApiResult<Restored> {
    let _one = app
        .backups
        .busy
        .try_lock()
        .map_err(|_| AppError::conflict("another backup is being read or restored"))?;
    let _settings = app.settings_lock.lock().await;
    app.save_voices().await;
    app.save_mics();
    // The pre-restore copy and the database each need some space.
    let size = |p: &std::path::Path| std::fs::metadata(p).map_or(0, |m| m.len());
    room(app, size(&j.path) * 4 + size(&app.cfg.data_dir.join("karaoke.db")) * 2)?;
    let old = app.settings();
    let (path, trusted, now, take) = (j.path.clone(), j.trusted, old.clone(), j.take);
    let stage = backup::temp(&app.cfg.data_dir);
    let (stage, scan, new, mut names) = blocking(move || {
        std::fs::create_dir_all(&stage)?;
        let stage = Temp(stage);
        let s = backup::scan(&path, trusted, Some(&stage.0))?;
        let (new, names) = backup::new_settings(&now, &s, take)?;
        Ok((stage, s, new, names))
    })
    .await?;
    let new = allowed(app, &old, new, &j.me).await?;
    if new.network == old.network {
        names.retain(|n| !n.starts_with("network."));
    }
    // Switch the settings first: that can fail because of the disk and so on, and nothing has been
    // touched at that point. Switch them back if the database fails.
    app.apply_settings(new).await?;
    let (a, before) = (app.clone(), old.clone());
    let done = blocking(move || {
        let data = &a.cfg.data_dir;
        let (mut kept, mut swap) = (None, None);
        let r = a.db.write_sync(|c| -> ApiResult<Applied> {
            kept = Some(backup::before(c, data, &before)?);
            let you = backup::who_am_i(c, &scan, &j.me, j.you.clone())?;
            let r = backup::apply(
                c,
                &Plan {
                    file: &j.path,
                    scan: &scan,
                    mode: j.mode,
                    me: &j.me,
                    you,
                    trusted: j.trusted,
                    data,
                },
            )?;
            swap = Some(Swap::run(&r.pictures, &stage.0)?);
            Ok(r)
        });
        match r {
            Ok(r) => {
                if let Some(s) = swap {
                    s.keep();
                }
                backup::prune(data, now_ms());
                Ok((r, kept))
            }
            // Move the images back first, then delete the temporary folder.
            Err(e) => {
                drop(swap);
                if let Some(id) = kept {
                    backup::forget(data, &id);
                }
                Err(e)
            }
        }
    })
    .await;
    let (r, kept) = match done {
        Ok(x) => x,
        Err(e) => {
            if let Err(e) = app.apply_settings((*old).clone()).await {
                tracing::error!("put back the settings: {}", e.0.message);
            }
            return Err(e);
        }
    };
    // The data has already been replaced, so a failed notification does not count as a failed
    // restore.
    if let Err(e) = announce(app, &r).await {
        tracing::error!("announce the restored accounts: {}", e.0.message);
    }
    let undo = backup::copies(&app.cfg.data_dir).into_iter().find(|x| kept.as_ref() == Some(&x.id));
    Ok(Restored { effect: r.effect, settings: names, undo })
}
/// The same rule as the settings page: when the owner has no long enough PIN, other devices must
/// not be allowed to connect. If not satisfied, the network settings stay as they are.
async fn allowed(
    app: &AppState,
    old: &AppSettings,
    mut new: AppSettings,
    me: &str,
) -> ApiResult<AppSettings> {
    if new.network == old.network {
        return Ok(new);
    }
    let id = me.to_string();
    let (short, none) = app
        .db
        .read(move |c| Ok((profiles::short_owner_pin(c)?, profiles::pin_hash(c, &id)?.is_none())))
        .await?;
    let opens = (new.network.lan && !old.network.lan && none)
        || (app.reachable(&new.network) && !app.reachable(&old.network) && (short || none));
    if opens {
        new.network = old.network.clone();
    }
    settings::validate(&mut new)?;
    Ok(new)
}
/// Shows the new content to people already connected, and disconnects removed people immediately.
async fn announce(app: &AppState, r: &Applied) -> ApiResult<()> {
    for h in &r.revoked {
        let _ = app.revoked.send(h.clone());
    }
    let (fx, limits, all) = app
        .db
        .read(|c| Ok((profiles::all_fx(c)?, profiles::queue_limits(c)?, profiles::list(c)?)))
        .await?;
    for p in &all {
        app.voices.set(&p.id, None);
    }
    for (id, v) in fx {
        app.voices.set(&id, Some(v));
    }
    app.voices.set_limits(limits);
    for p in &all {
        app.profile_changed(p);
    }
    for l in &r.lists {
        app.playlist_changed(l);
    }
    app.sync_rooms();
    Ok(())
}
