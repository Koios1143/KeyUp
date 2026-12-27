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
    // The stage on the host can record for the singers of the current song; others can only record
    // under their own name.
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
    // Only the room knows who sang with whom.
    (p.take, p.relay, p.voice) = (None, None, None);
    if !app.settings().features.scoring {
        p.score = None;
    }
    let (id, song, solo) = (p.id.clone(), p.song_id.clone(), p.room_id.is_none());
    let new = app.db.read(move |c| performances::get(c, &id)).await?.is_none();
    let p = app.record(p, None).await?;
    // For songs sung through a room, the count is kept by the room flow.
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
/// Deletes only the recording; the score stays.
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
/// Right after the stage finishes a song, the person who has the stage open uploads the recordings
/// for the singers.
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
/// `also`: other scores that shared the same microphone, comma-separated, using the same file.
/// `meta`: how to align the dry voice, without backing track, with the song (VoiceMeta).
#[derive(serde::Deserialize)]
pub struct Also {
    #[serde(default)]
    also: String,
    #[serde(default)]
    meta: Option<String>,
}
/// Checks the alignment data sent by the client.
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
/// For songs sung in a room, the recording switch of that song applies; for solo practice, the
/// singing settings.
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
    // The host turning recording on does not mean the person consented. With a shared microphone,
    // the file contains everyone's voice, so everyone must consent.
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
    // The host itself and the owner have no personal total limit. Someone signed in as a guest gets
    // the guest limit even on the host, consistent with uploads.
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
    // Uploading takes several minutes, during which someone may opt out. A file that was not saved
    // is deleted by `hold`.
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
                // The score was deleted during the upload: nobody will use the file.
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
    // Release the reserved space only after the database has been written.
    drop(hold);
    super::takes::forget(&app, &super::takes::key(&saved)).await;
    Ok(Json(saved))
}
/// Only the person, those who sang along and the owner can listen to a recording.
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
