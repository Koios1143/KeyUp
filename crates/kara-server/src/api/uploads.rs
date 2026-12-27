//! 分段上傳。大檔（尤其是 `.kara`）斷線後從已收到的位置繼續。
//!
//! 已收到多少以暫存檔的長度為準，所以伺服器重新啟動後也能續傳。
use super::{
    Body, Q,
    imports::{can_import, is_media, limit as rate, safe_name},
};
use crate::{
    error::{ApiResult, AppError},
    security::Auth,
    state::{App, AppState},
    util::{is_id, new_id, write_atomic},
};
use axum::{
    Json,
    body::Body as Raw,
    extract::{Path, State},
    http::StatusCode,
};
use futures_util::StreamExt;
use kara_core::*;
use std::{path::PathBuf, time::Duration};
use tokio::io::AsyncWriteExt;

const MAX_MEDIA: u64 = 4 << 30;
const MAX_ARCHIVE: u64 = 64 << 30;
/// 建議的分段大小；最後一段可以更小。
const CHUNK: u64 = 16 << 20;
const MAX_CHUNK: u64 = 256 << 20;
/// 上傳後至少留這麼多空間，資料庫與錄音才不會寫不進去。
const SPARE: u64 = 1 << 30;
/// 每個人的上傳檔合計上限。歌曲製作完成後檔案會刪除，額度跟著釋放。
const GUEST_TOTAL: u64 = 1 << 30;
const MEMBER_TOTAL: u64 = 100 << 30;
/// 所有訪客合計，因為要當訪客很容易。
const GUESTS_TOTAL: u64 = 20 << 30;
/// 寫入時每隔這麼多就再看一次剩餘空間。
const CHECK_EVERY: u64 = 64 << 20;
/// 沒傳完的上傳保留多久。
pub const UNFINISHED: Duration = Duration::from_secs(86_400);
/// 預告之後什麼都沒傳的，只保留這麼久。
const UNSTARTED: Duration = Duration::from_secs(3600);
/// 一段時間沒有資料就放棄這次連線，讓用戶端可以重新接續。
pub const STALL: Duration = Duration::from_secs(30);

pub fn is_archive(p: &std::path::Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("kara"))
}
pub fn limit(name: &str) -> u64 {
    if is_archive(name.as_ref()) { MAX_ARCHIVE } else { MAX_MEDIA }
}
pub fn dir(app: &App, id: &str) -> ApiResult<PathBuf> {
    if is_id(id) {
        Ok(app.cfg.data_dir.join("uploads").join(id))
    } else {
        Err(AppError::not_found("upload"))
    }
}
/// 已完成的上傳檔。
pub fn find(app: &App, id: &str, archive: bool) -> ApiResult<PathBuf> {
    let ok = |p: &PathBuf| p.is_file() && if archive { is_archive(p) } else { is_media(p) };
    std::fs::read_dir(dir(app, id)?)
        .ok()
        .and_then(|mut d| d.find_map(|e| e.ok().map(|e| e.path()).filter(ok)))
        .ok_or_else(|| AppError::not_found("upload"))
}

// 副檔名 .part 的檔案不會被當成上傳內容。
const META: &str = "meta.part";
const DATA: &str = "data.part";
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Meta {
    name: String,
    bytes: u64,
    by: Id,
    #[serde(default)]
    guest: bool,
}
#[derive(serde::Serialize)]
pub struct Status {
    upload_id: Id,
    name: String,
    bytes: u64,
    offset: u64,
    done: bool,
    chunk: u64,
}

/// 只有開始上傳的人能繼續。`by` 是使用者編號，或 `compute:<編號>`。
pub fn open(app: &App, by: &str, id: &str) -> ApiResult<(PathBuf, Meta)> {
    let d = dir(app, id)?;
    let m: Meta = crate::library::read_json(&d.join(META))?
        .filter(|m: &Meta| m.by == by)
        .ok_or_else(|| AppError::not_found("upload"))?;
    Ok((d, m))
}
/// 這個人自己上傳的檔案。
pub fn own(app: &App, by: &str, id: &str, archive: bool) -> ApiResult<PathBuf> {
    open(app, by, id)?;
    find(app, id, archive)
}

pub fn too_large() -> AppError {
    AppError::new(ErrorCode::FileTooLarge, "file is too large")
}
fn full() -> AppError {
    AppError::new(ErrorCode::DiskFull, "not enough disk space")
}
/// 寫入時的空間檢查，錄音也用。
pub struct Space<'a> {
    app: &'a App,
    next: u64,
}
impl<'a> Space<'a> {
    pub fn new(app: &'a App) -> Self {
        Self { app, next: 0 }
    }
    /// `written` 是這次已寫入的長度。
    pub fn check(&mut self, written: u64) -> ApiResult<()> {
        if written < self.next {
            return Ok(());
        }
        self.next = written + CHECK_EVERY;
        if free(self.app).is_some_and(|f| f < SPARE) { Err(full()) } else { Ok(()) }
    }
}
fn free(app: &App) -> Option<u64> {
    (app.cfg.disk_free)(&app.cfg.data_dir)
}
/// 已經用掉與預留的空間。
#[derive(Default)]
struct Used {
    mine: u64,
    guests: u64,
    /** 預留但還沒寫入的 */
    open: u64,
}
fn used_by_uploads(app: &App, by: &str) -> Used {
    let mut u = Used::default();
    for e in std::fs::read_dir(app.cfg.data_dir.join("uploads")).into_iter().flatten().flatten() {
        let Ok(Some(m)) = crate::library::read_json::<Meta>(&e.path().join(META)) else { continue };
        let written = if e.path().join(&m.name).is_file() {
            m.bytes
        } else {
            std::fs::metadata(e.path().join(DATA)).map_or(0, |x| x.len())
        };
        let size = m.bytes.max(written);
        if m.by == by {
            u.mine += size;
        }
        if m.guest {
            u.guests += size;
        }
        u.open += size - written;
    }
    u
}
/// 決定要預留多少。沒有預告長度時預留上限，所以同時送出再多也不會超過。
fn reserve(app: &App, announced: Option<u64>, most: u64, left: u64, open: u64) -> ApiResult<u64> {
    let quota = || AppError::new(ErrorCode::UploadQuota, "too much stored data");
    // 其他還沒傳完的部分也算用掉了。
    let room = free(app).map_or(u64::MAX, |f| f.saturating_sub(open).saturating_sub(SPARE));
    if left == 0 {
        return Err(quota());
    }
    match announced {
        Some(n) if n > left => Err(quota()),
        Some(n) if n > room => Err(full()),
        Some(n) => Ok(n),
        None if room == 0 => Err(full()),
        None => Ok(most.min(left).min(room)),
    }
}
/// 檢查總量與剩餘空間，再登記新的上傳；兩件事一次做完，同時送出的請求才不會各自通過。
/// 登記的長度就是這次最多能寫的長度。
fn admit(
    app: &App,
    by: Id,
    role: Role,
    name: String,
    most: u64,
    announced: Option<u64>,
) -> ApiResult<(Id, PathBuf, Meta)> {
    let _gate = app.upload_gate.lock().unwrap_or_else(|e| e.into_inner());
    let (u, guest) = (used_by_uploads(app, &by), role == Role::Guest);
    let left = match role {
        Role::Owner => u64::MAX,
        Role::Member => MEMBER_TOTAL.saturating_sub(u.mine),
        Role::Guest => {
            GUEST_TOTAL.saturating_sub(u.mine).min(GUESTS_TOTAL.saturating_sub(u.guests))
        }
    };
    let bytes = reserve(app, announced, most, left, u.open + held(app).open)?;
    let id = new_id();
    let d = dir(app, &id)?;
    std::fs::create_dir_all(&d)?;
    let m = Meta { name, bytes, by, guest };
    write_atomic(&d.join(META), &serde_json::to_vec(&m)?)?;
    std::fs::File::create(d.join(DATA))?;
    Ok((id, d, m))
}

// ---- 錄音 ----
pub const MAX_RECORDING: u64 = 300 << 20;
const GUEST_RECORDINGS: u64 = 500 << 20;
const GUESTS_RECORDINGS: u64 = 20 << 30;
const MEMBER_RECORDINGS: u64 = 20 << 30;
/// 正在接收的錄音預留的空間。
pub struct Held {
    by: Id,
    guest: bool,
    bytes: u64,
}
fn held(app: &App) -> Used {
    app.recordings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .fold(Used::default(), |u, h| Used { open: u.open + h.bytes, ..u })
}
/// 預留到這個值消失為止，暫存檔也一起刪除。要等資料庫寫完才能放掉，否則中間的請求會少算這一份。
pub struct Hold {
    app: AppState,
    key: u64,
    pub max: u64,
    pub part: PathBuf,
}
impl Drop for Hold {
    fn drop(&mut self) {
        self.app.recordings.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.key);
        sweep(self.part.clone());
    }
}
/// 為一份錄音預留空間。`by` 是 None 時不限制個人總量（主機本人與擁有者）。`except` 是即將被取代的那一份。
pub async fn hold_recording(
    app: &AppState,
    by: Option<Profile>,
    except: Id,
    announced: Option<u64>,
    part: PathBuf,
) -> ApiResult<Hold> {
    if announced.is_some_and(|n| n > MAX_RECORDING) {
        return Err(too_large());
    }
    let a = app.clone();
    app.db.read(move |c| {
        let _gate = a.upload_gate.lock().unwrap_or_else(|e| e.into_inner());
        let (id, guest) = by.as_ref().map_or((String::new(), false), |p| (p.id.clone(), p.role == Role::Guest));
        // 先看預留再讀資料庫：剛寫完的那一份至少會出現在其中一邊。
        let (mut mine, mut guests, mut open) = (0, 0, used_by_uploads(&a, "").open);
        for h in a.recordings.lock().unwrap_or_else(|e| e.into_inner()).values() {
            open += h.bytes;
            if h.by == id { mine += h.bytes; }
            if h.guest { guests += h.bytes; }
        }
        let left = if by.is_none() { u64::MAX } else {
            let dir = a.cfg.data_dir.join("recordings");
            // 合唱共用同一個檔案，只算一次。訪客帳號到期後，錄音仍算在訪客的總量裡。
            let mut q = c.prepare("SELECT recording,MAX(p.profile_id IS ?1),MAX(p.profile_id IS NULL OR x.role='guest' OR x.pending=1) FROM performances p LEFT JOIN profiles x ON x.id=p.profile_id WHERE recording IS NOT NULL AND p.id!=?2 GROUP BY recording")?;
            for r in q.query_map([&id, &except], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?, r.get::<_, bool>(2)?)))? {
                let (file, own, by_guest) = r?;
                let n = std::fs::metadata(dir.join(file)).map_or(0, |m| m.len());
                if own { mine += n; }
                if by_guest { guests += n; }
            }
            if guest { GUEST_RECORDINGS.saturating_sub(mine).min(GUESTS_RECORDINGS.saturating_sub(guests)) } else { MEMBER_RECORDINGS.saturating_sub(mine) }
        };
        let max = reserve(&a, announced, MAX_RECORDING, left, open)?;
        let mut h = a.recordings.lock().unwrap_or_else(|e| e.into_inner());
        let key = h.keys().max().map_or(0, |k| k + 1);
        h.insert(key, Held { by: id, guest, bytes: max });
        drop(h);
        Ok(Hold { app: a.clone(), key, max, part })
    }).await
}

/// 刪除沒傳完的檔案或資料夾。用戶端中途離開時，寫入可能還沒停，所以多試幾次。
pub fn sweep(p: PathBuf) {
    if !p.exists() {
        return;
    }
    let Ok(rt) = tokio::runtime::Handle::try_current() else { return };
    rt.spawn(async move {
        for _ in 0..20 {
            let _ = if p.is_dir() {
                tokio::fs::remove_dir_all(&p).await
            } else {
                tokio::fs::remove_file(&p).await
            };
            if !p.exists() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    });
}
/// 沒有完成就離開時，整個刪除，額度才會釋放。
struct Unfinished(Option<PathBuf>);
impl Drop for Unfinished {
    fn drop(&mut self) {
        if let Some(d) = self.0.take() {
            sweep(d);
        }
    }
}
/// 一次送完的上傳（multipart）。失敗就整個刪除。
pub async fn whole(
    app: &App,
    by: Id,
    role: Role,
    name: String,
    most: u64,
    announced: Option<u64>,
    body: impl futures_util::Stream<Item = ApiResult<axum::body::Bytes>>,
) -> ApiResult<Id> {
    let (id, d, mut m) = admit(app, by, role, name, most, announced.map(|n| n.min(most)))?;
    let mut undo = Unfinished(Some(d.clone()));
    let max = m.bytes;
    let _one = Writing::start(app, &id)?;
    let r: ApiResult<()> = async {
        let mut f = tokio::fs::File::create(d.join(DATA)).await?;
        let (mut n, mut space) = (0u64, Space::new(app));
        futures_util::pin_mut!(body);
        while let Some(chunk) = tokio::time::timeout(STALL, body.next())
            .await
            .map_err(|_| AppError::invalid("upload stalled"))?
        {
            let chunk = chunk?;
            space.check(n)?;
            n += chunk.len() as u64;
            if n > max {
                return Err(if max < most {
                    AppError::new(ErrorCode::UploadQuota, "too much uploaded data is waiting")
                } else {
                    too_large()
                });
            }
            f.write_all(&chunk).await?;
        }
        if n == 0 {
            return Err(AppError::invalid("file is empty"));
        }
        f.sync_all().await?;
        drop(f);
        m.bytes = n;
        write_atomic(&d.join(META), &serde_json::to_vec(&m)?)?;
        Ok(tokio::fs::rename(d.join(DATA), d.join(&m.name)).await?)
    }
    .await;
    if let Err(e) = r {
        if tokio::fs::remove_dir_all(&d).await.is_ok() {
            undo.0 = None;
        }
        return Err(e);
    }
    undo.0 = None;
    Ok(id)
}
/// 只在這次請求裡用的上傳：這個值消失時刪除。
pub struct Temporary {
    dir: Unfinished,
    name: &'static str,
}
impl Temporary {
    pub fn file(&self) -> PathBuf {
        self.dir.0.clone().unwrap_or_default().join(self.name)
    }
}
pub async fn hold(
    app: &App,
    by: Id,
    role: Role,
    most: u64,
    announced: Option<u64>,
    body: impl futures_util::Stream<Item = ApiResult<axum::body::Bytes>>,
) -> ApiResult<Temporary> {
    // 沒有副檔名，所以不會被當成可以匯入的上傳。
    let name = "file";
    let id = whole(app, by, role, name.into(), most, announced, body).await?;
    Ok(Temporary { dir: Unfinished(Some(dir(app, &id)?)), name })
}
/// 工作完成後刪除用掉的上傳檔；同一個檔案還有別的工作在用時留著。
pub async fn used(app: &App, job: &str) {
    let d = {
        let mut g = app.job_uploads.lock().unwrap_or_else(|e| e.into_inner());
        let Some(up) = g.remove(job) else { return };
        if g.values().any(|u| *u == up) {
            return;
        }
        dir(app, &up)
    };
    if let Ok(d) = d {
        let _ = tokio::fs::remove_dir_all(d).await;
    }
}
/// 每小時：刪除一天沒有進展或一小時還沒開始的上傳、放了七天的檔案，以及 `kept` 以外的錄音。
pub fn clean(app: &App, kept: Option<std::collections::HashSet<String>>) {
    let old = |m: std::io::Result<std::fs::Metadata>, d: Duration| {
        m.and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e > d)
    };
    for e in std::fs::read_dir(app.cfg.data_dir.join("uploads")).into_iter().flatten().flatten() {
        let data = std::fs::metadata(e.path().join(DATA));
        let wait = if data.as_ref().is_ok_and(|m| m.len() == 0) { UNSTARTED } else { UNFINISHED };
        if old(data, wait) || old(e.metadata(), 7 * UNFINISHED) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    // 收到一半時程式中斷，或成績已經刪除的錄音。剛寫好的可能還沒登記，所以等一小時。
    for e in std::fs::read_dir(app.cfg.data_dir.join("recordings")).into_iter().flatten().flatten()
    {
        let part = e.path().extension().is_some_and(|x| x == "part");
        let gone =
            !part && kept.as_ref().is_some_and(|k| !k.contains(&*e.file_name().to_string_lossy()));
        if (part && old(e.metadata(), UNFINISHED)) || (gone && old(e.metadata(), UNSTARTED)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

pub fn state(app: &App, by: &str, id: &str) -> ApiResult<Status> {
    let (d, m) = open(app, by, id)?;
    Ok(status(id, &d, &m))
}
fn status(id: &str, d: &std::path::Path, m: &Meta) -> Status {
    let done = d.join(&m.name).is_file();
    let offset =
        if done { m.bytes } else { std::fs::metadata(d.join(DATA)).map_or(0, |x| x.len()) };
    Status {
        upload_id: id.into(),
        name: m.name.clone(),
        bytes: m.bytes,
        offset,
        done,
        chunk: CHUNK,
    }
}

#[derive(serde::Deserialize)]
pub struct New {
    pub name: String,
    bytes: u64,
}
pub async fn create(
    State(app): State<AppState>,
    auth: Auth,
    Body(b): Body<New>,
) -> ApiResult<(StatusCode, Json<Status>)> {
    let me = can_import(&app, &auth)?;
    rate(&app, me, "upload", 60)?;
    Ok((StatusCode::CREATED, Json(begin(&app, me.id.clone(), me.role, b)?)))
}
pub fn begin(app: &App, by: Id, role: Role, b: New) -> ApiResult<Status> {
    let name = safe_name(&b.name)?;
    let most = limit(&name);
    if b.bytes == 0 {
        return Err(AppError::invalid("file is empty"));
    }
    if b.bytes > most {
        return Err(too_large());
    }
    let (id, d, m) = admit(app, by, role, name, most, Some(b.bytes))?;
    Ok(status(&id, &d, &m))
}
pub async fn get(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Status>> {
    Ok(Json(state(&app, &auth.login()?.id, &id)?))
}

/// 同一個上傳一次只有一條連線能寫。
struct Writing<'a>(&'a App, Id);
impl<'a> Writing<'a> {
    fn start(app: &'a App, id: &str) -> ApiResult<Self> {
        if app.uploading.lock().unwrap_or_else(|e| e.into_inner()).insert(id.into()) {
            Ok(Self(app, id.into()))
        } else {
            Err(AppError::conflict("another request is writing this upload"))
        }
    }
}
impl Drop for Writing<'_> {
    fn drop(&mut self) {
        self.0.uploading.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.1);
    }
}

#[derive(serde::Deserialize)]
pub struct At {
    offset: u64,
}
pub async fn put(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Q(at): Q<At>,
    body: Raw,
) -> ApiResult<Json<Status>> {
    Ok(Json(write(&app, &auth.login()?.id, &id, at, body).await?))
}
pub async fn write(app: &App, by: &str, id: &str, at: At, body: Raw) -> ApiResult<Status> {
    let (d, m) = open(app, by, id)?;
    let _one = Writing::start(app, id)?;
    let now = status(id, &d, &m);
    if now.done {
        return Ok(now);
    }
    if at.offset != now.offset {
        return Err(AppError::conflict(format!("expected offset {}", now.offset)));
    }
    let mut f = tokio::fs::OpenOptions::new().append(true).open(d.join(DATA)).await?;
    let (mut n, mut s) = (now.offset, body.into_data_stream());
    let end = m.bytes.min(now.offset + MAX_CHUNK);
    let got: ApiResult<()> = async {
        let mut space = Space::new(app);
        loop {
            space.check(n - now.offset)?;
            let Some(chunk) = tokio::time::timeout(STALL, s.next())
                .await
                .map_err(|_| AppError::invalid("upload stalled"))?
            else {
                return Ok(());
            };
            let chunk = chunk.map_err(|_| AppError::invalid("upload interrupted"))?;
            if n + chunk.len() as u64 > end {
                return Err(AppError::invalid("more data than announced"));
            }
            f.write_all(&chunk).await?;
            n += chunk.len() as u64;
        }
    }
    .await;
    // 中斷時已寫入的部分仍然有效，下次從那裡繼續。
    f.flush().await?;
    got?;
    if n == m.bytes {
        f.sync_all().await?;
        drop(f);
        tokio::fs::rename(d.join(DATA), d.join(&m.name)).await?;
    }
    Ok(status(id, &d, &m))
}
pub async fn remove(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let (d, _) = open(&app, &auth.login()?.id, &id)?;
    let _one = Writing::start(&app, &id)?;
    tokio::fs::remove_dir_all(d).await?;
    Ok(StatusCode::NO_CONTENT)
}
