use super::Body;
use crate::{
    error::{ApiResult, AppError},
    files, library, performances,
    security::Auth,
    state::AppState,
    util::{is_id, new_id, now_ms},
};
use axum::{
    Json,
    body::Body as Raw,
    extract::{Path, Query, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::Response,
};
use futures_util::StreamExt;
use kara_core::*;
use tokio::io::AsyncWriteExt;

const DAY: f64 = 86_400_000.0;
const UPLOAD_MS: f64 = 600_000.0;

pub async fn create(
    State(app): State<AppState>,
    auth: Auth,
    Body(mut p): Body<Performance>,
) -> ApiResult<(StatusCode, Json<Performance>)> {
    // 主機上的舞台可以替目前歌曲的歌手記錄；其他人只能記在自己名下。
    let me = auth.id().map(str::to_string);
    let singer = |id: &str| {
        let g = app.rooms.local().lock();
        g.room
            .current
            .iter()
            .flat_map(|c| &c.singers)
            .any(|s| s.profile.as_ref().is_some_and(|x| x.id == id))
    };
    p.profile_id = match (&p.profile_id, auth.peer.local) {
        (Some(id), true) if singer(id) => Some(id.clone()),
        _ => {
            auth.login()?;
            me
        }
    };
    if !is_id(&p.id) {
        p.id = new_id();
    }
    let now = now_ms();
    if !(now - 7.0 * DAY..=now).contains(&p.sung_at) {
        p.sung_at = now;
    }
    p.partners.retain(|x| Some(x) != p.profile_id.as_ref());
    // 只有房間知道誰和誰一起唱。
    (p.take, p.relay, p.voice) = (None, None, None);
    if !app.settings().features.scoring {
        p.score = None;
    }
    let (id, song, solo) = (p.id.clone(), p.song_id.clone(), p.room_id.is_none());
    let new = app.db.read(move |c| performances::get(c, &id)).await?.is_none();
    let p = app.record(p, None).await?;
    // 經由房間唱的歌，次數由房間流程計算。
    if solo
        && new
        && let Some(s) = app
            .db
            .write(move |c| {
                library::mark_played(c, &song)?;
                library::get(c, &song)
            })
            .await?
    {
        app.song_changed(&s);
    }
    Ok((if new { StatusCode::CREATED } else { StatusCode::OK }, Json(p)))
}
pub(super) async fn load(app: &AppState, id: String) -> ApiResult<Performance> {
    app.db
        .read(move |c| performances::get(c, &id)?.ok_or_else(|| AppError::not_found("performance")))
        .await
}
pub(super) fn is_mine(auth: &Auth, p: &Performance) -> bool {
    auth.role() == Some(Role::Owner)
        || (p.profile_id.is_some() && auth.id() == p.profile_id.as_deref())
}

pub async fn get(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Performance>> {
    auth.reader()?;
    let p = load(&app, id).await?;
    if !is_mine(&auth, &p)
        && let Some(who) = p.profile_id.clone()
        && !super::accounts::public_scores(&app, who).await?
    {
        return Err(AppError::forbidden("scores are private"));
    }
    Ok(Json(p))
}
pub async fn delete(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    auth.login()?;
    let p = load(&app, id.clone()).await?;
    if !is_mine(&auth, &p) {
        return Err(AppError::forbidden("not your performance"));
    }
    let take = super::takes::key(&p);
    let (file, who) = app
        .db
        .write(move |c| {
            let file = performances::forget_recording(c, &id)?;
            let xp: f64 =
                c.query_row("DELETE FROM performances WHERE id=?1 RETURNING xp", [&id], |r| {
                    r.get(0)
                })?;
            if let Some(who) = &p.profile_id {
                let left: f64 = c.query_row(
                    "UPDATE profiles SET xp=MAX(0,xp-?2) WHERE id=?1 RETURNING xp",
                    rusqlite::params![who, xp],
                    |r| r.get(0),
                )?;
                c.execute(
                    "UPDATE profiles SET level=?2 WHERE id=?1",
                    rusqlite::params![who, performances::level_of(left).0],
                )?;
            }
            Ok((
                file,
                match &p.profile_id {
                    Some(who) => crate::profiles::get(c, who)?,
                    None => None,
                },
            ))
        })
        .await?;
    if let Some(f) = file {
        let _ = tokio::fs::remove_file(app.cfg.data_dir.join("recordings").join(f)).await;
    }
    super::takes::forget(&app, &take).await;
    if let Some(p) = who {
        app.profile_changed(&p);
    }
    Ok(StatusCode::NO_CONTENT)
}
/// 只刪除錄音，成績留著。
pub async fn delete_recording(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    auth.login()?;
    let p = load(&app, id.clone()).await?;
    if !is_mine(&auth, &p) {
        return Err(AppError::forbidden("not your performance"));
    }
    if let Some(f) = app.db.write(move |c| performances::forget_recording(c, &id)).await? {
        let _ = tokio::fs::remove_file(app.cfg.data_dir.join("recordings").join(f)).await;
    }
    super::takes::forget(&app, &super::takes::key(&p)).await;
    Ok(StatusCode::NO_CONTENT)
}
/// 舞台剛唱完時，由開著舞台的人替歌手上傳錄音。
fn from_stage(app: &AppState, auth: &Auth, p: &Performance) -> bool {
    if p.recording.is_some() || now_ms() - p.sung_at > UPLOAD_MS {
        return false;
    }
    let (Some(me), Some(room)) =
        (auth.id(), app.rooms.all().into_iter().find(|r| p.room_id.as_ref() == Some(&r.id)))
    else {
        return false;
    };
    room.lock().room.members.iter().any(|m| {
        m.connected && m.kind == ClientKind::Stage && m.profile.as_ref().is_some_and(|x| x.id == me)
    })
}
/// `also`：共用同一支麥克風的其他成績，以逗號分隔，使用同一個檔案。`meta`：沒有伴奏的原聲怎麼和歌曲對齊（VoiceMeta）。
#[derive(serde::Deserialize)]
pub struct Also {
    #[serde(default)]
    also: String,
    #[serde(default)]
    meta: Option<String>,
}
/// 檢查用戶端送來的對齊資料。
fn meta_of(s: &str) -> ApiResult<VoiceMeta> {
    let bad = || AppError::invalid("bad recording details");
    let mut m: VoiceMeta = serde_json::from_str(s).map_err(|_| bad())?;
    if !(0.25..=2.0).contains(&m.rate)
        || m.keys.len() > 500
        || m.keys.iter().any(|k| !k.at_ms.is_finite())
    {
        return Err(bad());
    }
    m.keys.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
    for k in &mut m.keys {
        (k.at_ms, k.key) = (k.at_ms.max(0.0), k.key.clamp(-12, 12));
    }
    if m.keys.first().is_none_or(|k| k.at_ms > 0.0) {
        let key = m.keys.first().map_or(0, |k| k.key);
        m.keys.insert(0, KeyMark { at_ms: 0.0, key });
    }
    m.fx = m.fx.map(|f| f.clamped());
    Ok(m)
}
/// 在房間裡唱的歌看那首歌的錄音開關，自己練唱看演唱設定。
async fn need_consent(
    app: &AppState,
    p: &Performance,
    people: &std::collections::HashSet<Option<Id>>,
) -> ApiResult<()> {
    if !app.settings().features.recording {
        return Err(AppError::disabled("recording"));
    }
    let room = p.room_id.as_ref().and_then(|r| app.rooms.by_id(r));
    let item = room.as_ref().zip(p.take.as_ref()).and_then(|(r, t)| r.lock().sung_item(t).cloned());
    let agreed: std::collections::HashSet<Id> = match (&item, &p.room_id) {
        (Some(i), _) => i.recorded().filter_map(|s| Some(s.profile.as_ref()?.id.clone())).collect(),
        (None, None) => app.agreed(people.iter().flatten().cloned()).await,
        _ => Default::default(),
    };
    if people.iter().all(|x| x.as_ref().is_some_and(|x| agreed.contains(x))) {
        Ok(())
    } else {
        Err(AppError::forbidden("the singer does not save recordings"))
    }
}
pub async fn put_recording(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Query(q): Query<Also>,
    headers: HeaderMap,
    body: Raw,
) -> ApiResult<Json<Performance>> {
    if !app.settings().features.recording {
        return Err(AppError::disabled("recording"));
    }
    let p = load(&app, id).await?;
    let allowed =
        |p: &Performance| auth.peer.local || is_mine(&auth, p) || from_stage(&app, &auth, p);
    if !allowed(&p) {
        return Err(AppError::forbidden("not your performance"));
    }
    let meta = q.meta.as_deref().map(meta_of).transpose()?;
    // 主機開啟錄音不代表本人同意。共用麥克風時，檔案裡有每個人的聲音，所以每個人都要同意。
    let mut people = std::collections::HashSet::from([p.profile_id.clone()]);
    let mut also = vec![];
    for id in q.also.split(',').filter(|i| !i.is_empty() && *i != p.id).take(8) {
        let x = load(&app, id.to_string()).await?;
        if p.room_id.is_none()
            || (&x.room_id, &x.song_id, &x.take) != (&p.room_id, &p.song_id, &p.take)
            || x.recording.is_some()
            || (x.sung_at - p.sung_at).abs() > UPLOAD_MS
        {
            return Err(AppError::invalid("not the same take"));
        }
        if !allowed(&x) {
            return Err(AppError::forbidden("not your performance"));
        }
        people.insert(x.profile_id);
        also.push(x.id);
    }
    need_consent(&app, &p, &people).await?;
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let ext = match mime.as_str() {
        "audio/webm" | "video/webm" => "weba",
        "audio/ogg" => "ogg",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/wav" | "audio/x-wav" | "audio/wave" => "wav",
        "audio/mp4" | "audio/aac" | "audio/x-m4a" => "m4a",
        "audio/mpeg" => "mp3",
        _ => {
            return Err(AppError::new(
                ErrorCode::UnsupportedFormat,
                "recording must be webm, ogg, flac, wav, m4a or mp3",
            ));
        }
    };
    if meta.is_some() && !matches!(ext, "flac" | "wav") {
        return Err(AppError::new(
            ErrorCode::UnsupportedFormat,
            "a voice without the music must be flac or wav",
        ));
    }
    let dir = app.cfg.data_dir.join("recordings");
    tokio::fs::create_dir_all(&dir).await?;
    let name = format!("{}.{ext}", p.id);
    let tmp =
        dir.join(format!("{}.{}.part", p.id, crate::util::hex(&crate::util::random_bytes::<4>())));
    // 主機本人與擁有者不限個人總量。以訪客登入的，在主機上也照訪客的上限，和上傳一致。
    let limited = match auth.role() {
        Some(Role::Owner) => None,
        Some(Role::Guest) => auth.profile.clone(),
        _ if auth.peer.local => None,
        _ => Some(auth.login()?.clone()),
    };
    let announced = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok());
    let hold =
        super::uploads::hold_recording(&app, limited, p.id.clone(), announced, tmp.clone()).await?;
    let written: ApiResult<()> = async {
        let mut f = tokio::fs::File::create(&tmp).await?;
        let (mut n, mut s) = (0u64, body.into_data_stream());
        let mut space = super::uploads::Space::new(&app);
        while let Some(chunk) = tokio::time::timeout(super::uploads::STALL, s.next())
            .await
            .map_err(|_| AppError::invalid("upload stalled"))?
        {
            let chunk = chunk.map_err(|_| AppError::invalid("upload interrupted"))?;
            space.check(n)?;
            n += chunk.len() as u64;
            if n > super::uploads::MAX_RECORDING {
                return Err(super::uploads::too_large());
            }
            if n > hold.max {
                return Err(AppError::new(ErrorCode::UploadQuota, "too many recordings"));
            }
            f.write_all(&chunk).await?;
        }
        if n == 0 {
            return Err(AppError::invalid("recording is empty"));
        }
        f.sync_all().await?;
        Ok(())
    }
    .await;
    written?;
    // 上傳要好幾分鐘，這段時間裡可能有人退出。沒有存下來的檔案由 `hold` 刪除。
    need_consent(&app, &p, &people).await?;
    tokio::fs::rename(&tmp, dir.join(&name)).await?;
    let id = p.id.clone();
    let saved = app
        .db
        .write(move |c| {
            use rusqlite::OptionalExtension;
            let Some(old) = c
                .query_row("SELECT recording FROM performances WHERE id=?1", [&id], |r| {
                    r.get::<_, Option<String>>(0)
                })
                .optional()?
            else {
                // 上傳途中成績被刪除：檔案沒有人會用到。
                let _ = std::fs::remove_file(dir.join(&name));
                return Err(AppError::not_found("performance"));
            };
            if let Some(o) = old.filter(|o| *o != name) {
                c.execute("UPDATE performances SET recording=?2 WHERE recording=?1", [&o, &name])?;
                let _ = std::fs::remove_file(dir.join(o));
            }
            for i in also.iter().chain([&id]) {
                performances::set_recording(c, i, &name, meta.as_ref())?;
            }
            performances::get(c, &id)?.ok_or_else(|| AppError::not_found("performance"))
        })
        .await?;
    // 資料庫寫完才放掉預留的空間。
    drop(hold);
    super::takes::forget(&app, &super::takes::key(&saved)).await;
    Ok(Json(saved))
}
/// 錄音只有本人、合唱者與擁有者能聽。
pub(super) async fn listenable(app: &AppState, auth: &Auth, id: String) -> ApiResult<Performance> {
    let me = auth.login()?.id.clone();
    let p = load(app, id).await?;
    if !is_mine(auth, &p) && !p.partners.contains(&me) {
        return Err(AppError::forbidden("recordings are private"));
    }
    Ok(p)
}
pub async fn recording(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    method: Method,
    headers: HeaderMap,
) -> ApiResult<Response> {
    listenable(&app, &auth, id.clone()).await?;
    let file = recording_file(&app, &id).await?;
    let mime = file.to_str().and_then(files::media_mime).unwrap_or("application/octet-stream");
    files::serve(&file, &method, &headers, mime, "private, no-cache").await
}
pub(super) async fn recording_file(app: &AppState, id: &str) -> ApiResult<std::path::PathBuf> {
    let id = id.to_string();
    let name = app
        .db
        .read(move |c| {
            Ok(c.query_row("SELECT recording FROM performances WHERE id=?1", [&id], |r| {
                r.get::<_, Option<String>>(0)
            })?)
        })
        .await?
        .ok_or_else(|| AppError::not_found("recording"))?;
    Ok(app.cfg.data_dir.join("recordings").join(name))
}
