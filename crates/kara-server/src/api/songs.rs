use super::{Body, Q};
use crate::{
    error::{ApiResult, AppError},
    files,
    library::{self, Page, SongQuery},
    performances,
    security::Auth,
    services::{LyricChoice, SongEdit, active},
    settings,
    state::AppState,
    util::{clean_text, is_color},
};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use kara_core::*;
use serde_json::Value;

pub async fn list(
    State(app): State<AppState>,
    auth: Auth,
    Q(q): Q<SongQuery>,
) -> ApiResult<Json<Page<Song>>> {
    auth.reader()?;
    let me = auth.id().map(str::to_string);
    Ok(Json(app.db.read(move |c| library::list(c, &q, me.as_deref())).await?))
}
pub(super) async fn song(app: &AppState, id: &str) -> ApiResult<Song> {
    let id = id.to_string();
    app.db.read(move |c| library::need(c, &id)).await
}
/// Reads a JSON file in the song package.
async fn package<T: serde::de::DeserializeOwned + Send + 'static>(
    app: &AppState,
    id: &str,
    name: &'static str,
) -> ApiResult<Option<T>> {
    let p = library::dir(&app.library(), id)?.join(name);
    tokio::task::spawn_blocking(move || library::read_json(&p)).await.map_err(AppError::internal)?
}
async fn store<T: serde::Serialize + Send + 'static>(
    app: &AppState,
    id: &str,
    name: &'static str,
    v: T,
) -> ApiResult<()> {
    let p = library::dir(&app.library(), id)?.join(name);
    tokio::task::spawn_blocking(move || {
        // When the folder has just been moved away, do not create a new one containing only this
        // file.
        if p.parent().is_none_or(|d| !d.is_dir()) {
            return Err(AppError::not_found("song"));
        }
        library::write_json(&p, &v)
    })
    .await
    .map_err(AppError::internal)?
}
/// Modifies song.json, updates the index and notifies everyone. `edit` receives the current content
/// of the file.
pub(crate) async fn edit_song(
    app: &AppState,
    id: &str,
    edit: impl FnOnce(&mut Song) + Send + 'static,
) -> ApiResult<Song> {
    let edit: SongEdit = Box::new(edit);
    let (cell, id) = (std::sync::Arc::new(std::sync::Mutex::new(Some(edit))), id.to_string());
    let c = cell.clone();
    let run = move |c: &std::sync::Mutex<Option<SongEdit>>, s: &mut Song| {
        if let Some(f) = c.lock().unwrap_or_else(|e| e.into_inner()).take() {
            f(s)
        }
    };
    match app.services.imports.update_song(&id, Box::new(move |s| run(&c, s))).await {
        Some(r) => r?,
        None => {
            let _one = app.package_lock.lock().await;
            let mut s: Song =
                package(app, &id, "song.json").await?.ok_or_else(|| AppError::not_found("song"))?;
            run(&cell, &mut s);
            store(app, &id, "song.json", library::SongFile { version: PACKAGE_VERSION, song: s })
                .await?;
        }
    }
    refresh(app, &id).await
}
/// Rereads song.json, updates the index and notifies everyone.
pub(super) async fn refresh(app: &AppState, id: &str) -> ApiResult<Song> {
    let s = library::reindex(&app.db, &app.library(), id)
        .await?
        .ok_or_else(|| AppError::not_found("song"))?;
    app.song_changed(&s);
    Ok(s)
}

pub async fn get(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Song>> {
    auth.reader()?;
    Ok(Json(song(&app, &id).await?))
}

pub async fn patch(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Body(p): Body<Value>,
) -> ApiResult<Json<Song>> {
    auth.member()?;
    const ALLOWED: [&str; 16] = [
        "duet",
        "temporary",
        "title",
        "title_reading",
        "artist",
        "artist_reading",
        "album",
        "year",
        "lang",
        "tags",
        "musical_key",
        "bpm",
        "preview_ms",
        "color",
        "difficulty",
        "sections",
    ];
    if let Some(k) = p.as_object().and_then(|o| o.keys().find(|k| !ALLOWED.contains(&k.as_str()))) {
        return Err(AppError::invalid(format!("{k} cannot be changed here")));
    }
    let old = song(&app, &id).await?;
    let mut s: Song = settings::patch(&old, &p, &[])?;
    // A manually changed difficulty is no longer explained by the melody.
    if s.difficulty != old.difficulty {
        s.difficulty_parts = None;
    }
    s.title = clean_text(&s.title, 300);
    s.artist = clean_text(&s.artist, 300);
    for v in [&mut s.title_reading, &mut s.artist_reading, &mut s.album, &mut s.musical_key] {
        *v = v.as_deref().map(|x| clean_text(x, 300)).filter(|x| !x.is_empty());
    }
    s.tags = s.tags.iter().map(|t| clean_text(t, 40)).filter(|t| !t.is_empty()).take(30).collect();
    if s.title.is_empty() {
        return Err(AppError::invalid("title is required"));
    }
    if s.color.as_deref().is_some_and(|c| !is_color(c)) {
        return Err(AppError::invalid("color must be #rrggbb"));
    }
    if s.bpm.is_some_and(|b| !(20.0..=400.0).contains(&b)) {
        return Err(AppError::invalid("bpm must be 20-400"));
    }
    if s.difficulty.is_some_and(|d| !(1.0..=10.0).contains(&d)) {
        return Err(AppError::invalid("difficulty must be 1-10"));
    }
    if s.preview_ms > s.duration_ms
        || s.sections.len() > 200
        || s.sections.iter().any(|x| x.start_ms > x.end_ms)
    {
        return Err(AppError::invalid("time is out of range"));
    }
    if s.temporary && !old.temporary {
        return Err(AppError::invalid("a library song cannot become temporary"));
    }
    if old.temporary && !s.temporary {
        super::imports::can_keep(&app, &auth)?;
    }
    if !s.temporary {
        keep(&app, &id).await?;
    }
    // Write only the fields being changed this time; other fields may be being updated by the
    // import program.
    let keys: Vec<String> = p.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
    let new = serde_json::to_value(&s)?;
    Ok(Json(
        edit_song(&app, &id, move |cur| {
            let Ok(mut v) = serde_json::to_value(&*cur) else { return };
            for k in keys {
                v[&k] = new[&k].clone();
            }
            if let Ok(x) = serde_json::from_value(v) {
                *cur = x;
            }
        })
        .await?,
    ))
}

pub async fn delete(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let me = auth.member()?;
    let s = song(&app, &id).await?;
    if s.away {
        return Err(AppError::conflict("this song is on the library computer"));
    }
    if me.role != Role::Owner && s.added_by.as_ref() != Some(&me.id) {
        return Err(AppError::forbidden(
            "only the owner or whoever imported the song can delete it",
        ));
    }
    remove(&app, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}
/// Stops related jobs, deletes the song package and index, and removes it from rooms and playlists.
pub async fn remove(app: &AppState, id: &str) -> ApiResult<()> {
    let id = id.to_string();
    if let Some(r) = app.services.imports.delete_song(&id).await {
        r?;
    } else {
        let mine = |j: &&ImportJob| j.song_id.as_deref() == Some(&id) && active(j);
        for j in app.services.imports.jobs().await.iter().filter(mine) {
            let _ = app.services.imports.cancel(&j.id).await;
        }
        let (root, sid) = (app.library(), id.clone());
        tokio::task::spawn_blocking(move || library::drop_folder(&root, &sid))
            .await
            .map_err(AppError::internal)??;
    }
    forget(app, id).await
}
/// When the song package is already gone, clear the index and the playlist entries.
pub async fn forget_missing(app: &AppState, id: &str) -> ApiResult<()> {
    if library::dir(&app.library(), id)?.join("song.json").exists() {
        return Ok(());
    }
    forget(app, id.into()).await
}
async fn forget(app: &AppState, id: Id) -> ApiResult<()> {
    let sid = id.clone();
    app.db
        .write(move |c| {
            c.execute("DELETE FROM songs WHERE id=?1", [&sid])?;
            if crate::compute::library::still_there(c, &sid)? {
                return Ok(());
            }
            c.execute("DELETE FROM favorites WHERE song_id=?1", [&sid])?;
            c.execute("DELETE FROM playlist_items WHERE song_id=?1", [&sid])?;
            Ok(())
        })
        .await?;
    app.song_removed(&id);
    // Songs still in the song library are listed again, and favorites and playlists are kept.
    app.remote.list_again();
    Ok(())
}
/// Keeps the song of a one-time request in the library; songs already in the library are not
/// affected.
pub async fn keep(app: &AppState, id: &str) -> ApiResult<()> {
    if !song(app, id).await?.temporary {
        return Ok(());
    }
    match app.services.imports.keep_song(id).await {
        Some(r) => {
            r?;
            refresh(app, id).await?;
        }
        None => {
            edit_song(app, id, |s| s.temporary = false).await?;
        }
    }
    Ok(())
}

/// Lyrics and notes, plus the revision of the content. The revision is computed the same way as
/// `kara_pipeline::Library::chart_revision`.
async fn chart_at(app: &AppState, id: &str) -> ApiResult<Option<(Chart, String)>> {
    let b = match tokio::fs::read(library::dir(&app.library(), id)?.join("chart.json")).await {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    Ok(Some((serde_json::from_slice(&b)?, crate::util::sha256_hex(&b)[..16].into())))
}
fn with_version(v: impl serde::Serialize, at: &str) -> Response {
    ([(header::ETAG, format!("\"{at}\""))], Json(v)).into_response()
}
/// The revision the client read; not checked when absent or `*`. Compressed responses may carry a
/// weak ETag, and identical content counts as the same revision.
fn if_match(h: &HeaderMap) -> ApiResult<Option<String>> {
    Ok(h.get(header::IF_MATCH)
        .map(|v| {
            v.to_str()
                .map(|v| v.trim().trim_start_matches("W/").trim_matches('"').to_string())
                .map_err(|_| AppError::invalid("bad If-Match"))
        })
        .transpose()?
        .filter(|v| v != "*"))
}
/// When there are no lyrics yet, the revision is an empty string.
fn unchanged(now: Option<&(Chart, String)>, expected: Option<&str>) -> ApiResult<()> {
    if expected.is_some_and(|e| e != now.map_or("", |n| &n.1)) {
        Err(AppError::conflict("someone else has changed this chart"))
    } else {
        Ok(())
    }
}
pub async fn chart(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    auth.reader()?;
    let (ch, v) = chart_at(&app, &id).await?.ok_or_else(|| AppError::not_found("chart"))?;
    Ok(with_version(ch, &v))
}
/// With `If-Match`, returns 409 if someone else has changed it, without overwriting.
pub async fn put_chart(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    headers: HeaderMap,
    Body(mut ch): Body<Chart>,
) -> ApiResult<Response> {
    auth.member()?;
    let s = song(&app, &id).await?;
    library::validate_chart(&ch, &s)?;
    ch.version = PACKAGE_VERSION;
    let expected = if_match(&headers)?;
    let _one = app.chart_lock.lock().await;
    let old = chart_at(&app, &id).await?;
    unchanged(old.as_ref(), expected.as_deref())?;
    // The editor does not change beats and may not know about bar lines: keep them when the beats
    // are the same.
    if ch.downbeats_ms.is_empty()
        && let Some((o, _)) = &old
        && o.beats_ms == ch.beats_ms
    {
        ch.downbeats_ms = o.downbeats_ms.clone();
    }
    // Keep the previous version, so a bad save can be recovered.
    if let Some((old, _)) = old {
        store(&app, &id, "chart.prev.json", old).await?;
    }
    if let Some(r) = app.services.imports.save_chart(&ch, expected.as_deref()).await {
        let v = r?;
        refresh(&app, &id).await?;
        return Ok(with_version(ch, &v));
    }
    store(&app, &id, "chart.json", ch.clone()).await?;
    let (lyrics, melody, timing) = (
        !ch.lines.is_empty(),
        !ch.notes.is_empty(),
        !ch.lines.is_empty() && ch.lines.iter().all(|l| l.end_ms > 0),
    );
    let parts = ch
        .lines
        .iter()
        .map(|l| l.part)
        .filter(|p| *p != Part::All)
        .collect::<std::collections::HashSet<_>>()
        .len()
        .max(1) as u8;
    let outline = ch.clone();
    edit_song(&app, &id, move |s| {
        (s.readiness.lyrics, s.readiness.timing, s.readiness.melody, s.parts, s.contour) =
            (lyrics, timing, melody, parts, kara_dsp::contour(&outline, s.duration_ms));
    })
    .await?;
    let v = chart_at(&app, &id).await?.map(|c| c.1).unwrap_or_default();
    Ok(with_version(ch, &v))
}
/// Beats, without lyrics or notes, for the song selection screen to follow the rhythm. In the time
/// of the original song, without `offset_ms`.
pub async fn beats(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    auth.reader()?;
    song(&app, &id).await?;
    let (b, v) = chart_at(&app, &id)
        .await?
        .map(|(c, v)| (Beats { beats_ms: c.beats_ms, downbeats_ms: c.downbeats_ms }, v))
        .unwrap_or((Beats::default(), "none".into()));
    let keep = (header::CACHE_CONTROL, "private, max-age=300");
    if headers
        .get(header::IF_NONE_MATCH)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| h.trim_start_matches("W/").trim_matches('"') == v)
    {
        return Ok(
            (StatusCode::NOT_MODIFIED, [keep, (header::VARY, "authorization")]).into_response()
        );
    }
    Ok(([keep, (header::VARY, "authorization")], with_version(b, &v)).into_response())
}
pub async fn f0(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<F0Track>> {
    auth.reader()?;
    Ok(Json(package(&app, &id, "f0.json").await?.ok_or_else(|| AppError::not_found("f0 track"))?))
}
pub async fn conflicts(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<LyricConflict>>> {
    auth.reader()?;
    song(&app, &id).await?;
    Ok(Json(package(&app, &id, "conflicts.json").await?.unwrap_or_default()))
}
#[derive(serde::Deserialize)]
pub struct Resolve {
    use_heard: bool,
}
/// With `If-Match`, returns 409 if someone else has changed the lyrics. The `ETag` of the response
/// is the revision of the rewritten lyrics.
pub async fn resolve_conflict(
    State(app): State<AppState>,
    auth: Auth,
    Path((id, cid)): Path<(String, String)>,
    headers: HeaderMap,
    Body(b): Body<Resolve>,
) -> ApiResult<Response> {
    auth.member()?;
    let s = song(&app, &id).await?;
    let expected = if_match(&headers)?;
    let _one = app.chart_lock.lock().await;
    if let Some(r) =
        app.services.imports.resolve_conflict(&id, &cid, b.use_heard, expected.as_deref()).await
    {
        let (all, v) = r?;
        refresh(&app, &id).await?;
        return Ok(with_version(all, &v));
    }
    let old = chart_at(&app, &id).await?;
    unchanged(old.as_ref(), expected.as_deref())?;
    let mut all: Vec<LyricConflict> =
        package(&app, &id, "conflicts.json").await?.unwrap_or_default();
    let c = all.iter_mut().find(|c| c.id == cid).ok_or_else(|| AppError::not_found("conflict"))?;
    let mut ch = old.ok_or_else(|| AppError::not_found("chart"))?.0;
    // That line may have been deleted; the choice is still recorded.
    if c.use_heard != b.use_heard
        && let Some(i) = ch.lines.iter().position(|l| l.id == c.line_id)
    {
        let line = &mut ch.lines[i];
        let old: String = line.tokens.iter().map(|t| t.text.as_str()).collect();
        let (from, to) = if b.use_heard {
            (&c.source_text, &c.heard_text)
        } else {
            (&c.heard_text, &c.source_text)
        };
        // A conflict may be only a small part of a line; when the whole line has been edited by
        // hand, replace the whole line.
        let text = if old.contains(from.as_str()) && !from.is_empty() {
            old.replacen(from.as_str(), to, 1)
        } else {
            to.clone()
        };
        app.services.lyrics.rewrite_line(line, &text, s.lang);
        line.origin = if b.use_heard { LyricOrigin::Model } else { s.quality.origin };
        // The number of characters may change, so notes are remapped by time.
        let tokens = line.tokens.clone();
        for n in ch.notes.iter_mut().filter(|n| n.line == Some(i as u32)) {
            let mid = (n.start_ms + n.end_ms) / 2;
            n.token =
                tokens.iter().position(|t| (t.start_ms..t.end_ms).contains(&mid)).map(|x| x as u32);
        }
        store(&app, &id, "chart.json", ch).await?;
    }
    c.use_heard = b.use_heard;
    c.resolved = true;
    let left = all.iter().filter(|c| !c.resolved).count() as u32;
    store(&app, &id, "conflicts.json", all.clone()).await?;
    edit_song(&app, &id, move |s| {
        s.quality.conflicts = left;
        if left == 0 {
            s.quality.needs_review = false;
        }
    })
    .await?;
    let v = chart_at(&app, &id).await?.map(|c| c.1).unwrap_or_default();
    Ok(with_version(all, &v))
}
pub async fn candidates(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<LyricCandidate>>> {
    auth.member()?;
    song(&app, &id).await?;
    Ok(Json(app.services.imports.lyric_candidates(&id).await?))
}
#[derive(serde::Deserialize)]
#[serde(untagged)]
pub enum Apply {
    Text { text: String },
    Candidate { origin: LyricOrigin, external_id: String },
}
/// With `If-Match`, returns 409 if someone else has changed the lyrics, without aligning again.
pub async fn apply_lyrics(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    headers: HeaderMap,
    Body(b): Body<Apply>,
) -> ApiResult<(StatusCode, Json<ImportJob>)> {
    let me = auth.member()?;
    song(&app, &id).await?;
    let choice = match b {
        Apply::Text { text } if text.trim().is_empty() => {
            return Err(AppError::invalid("lyrics are empty"));
        }
        Apply::Text { text } => {
            library::check_lyrics(&text)?;
            LyricChoice::Text(text)
        }
        Apply::Candidate { origin, external_id } => LyricChoice::Candidate { origin, external_id },
    };
    let expected = if_match(&headers)?;
    let _one = app.chart_lock.lock().await;
    unchanged(chart_at(&app, &id).await?.as_ref(), expected.as_deref())?;
    Ok((
        StatusCode::ACCEPTED,
        Json(
            app.services
                .imports
                .apply_lyrics(&id, choice, Some(me.id.clone()), expected.as_deref())
                .await?,
        ),
    ))
}
#[derive(serde::Deserialize)]
pub struct Reprocess {
    stages: Vec<Stage>,
}
pub async fn reprocess(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Body(b): Body<Reprocess>,
) -> ApiResult<(StatusCode, Json<ImportJob>)> {
    let me = auth.member()?;
    song(&app, &id).await?;
    if b.stages.is_empty() {
        return Err(AppError::invalid("stages is empty"));
    }
    Ok((
        StatusCode::ACCEPTED,
        Json(app.services.imports.reprocess(&id, b.stages, Some(me.id.clone())).await?),
    ))
}

#[derive(serde::Deserialize)]
pub struct Version {
    v: Option<String>,
}
pub async fn file(
    State(app): State<AppState>,
    auth: Auth,
    Path((id, name)): Path<(String, String)>,
    Q(v): Q<Version>,
    method: Method,
    headers: HeaderMap,
) -> ApiResult<Response> {
    auth.reader()?;
    // Accept only plain file names, so there is no way out of the song package folder.
    let safe = name.len() <= 100
        && !name.starts_with('.')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    let (Some(mime), true) = (files::media_mime(&name), safe) else {
        return Err(AppError::not_found("file"));
    };
    let i = id.clone();
    // Songs still on the song library host only have a cover.
    if let Some(s) = app.db.read(move |c| library::get(c, &i)).await?.filter(|s| s.away) {
        if s.cover.is_none_or(|c| c.path != name) {
            return Err(AppError::not_found("file"));
        }
        return files::serve(
            &app.remote.away_cover(&id).await?,
            &method,
            &headers,
            mime,
            "private, max-age=3600, must-revalidate",
        )
        .await;
    }
    if !mime.starts_with("image/") {
        app.remote.library.touch(&id);
    }
    let path = library::dir(&app.library(), &id)?.join(&name);
    // Reprocessing replaces files: only URLs with ?v= are cached permanently; the rest are
    // revalidated by ETag every time.
    let cache = if v.v.is_some() {
        "private, max-age=31536000, immutable"
    } else {
        "private, max-age=3600, must-revalidate"
    };
    files::serve(&path, &method, &headers, mime, cache).await
}

#[derive(serde::Deserialize)]
pub struct Export {
    #[serde(default)]
    format: String,
}
pub async fn export(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Q(q): Q<Export>,
) -> ApiResult<Response> {
    auth.reader()?;
    if !["lrc", "elrc", "ass", "ttml", "ultrastar", "srt"].contains(&q.format.as_str()) {
        return Err(AppError::invalid("format must be lrc, elrc, ass, ttml, ultrastar or srt"));
    }
    let s = song(&app, &id).await?;
    let ch: Chart =
        package(&app, &id, "chart.json").await?.ok_or_else(|| AppError::not_found("chart"))?;
    let (mime, bytes) = app.services.lyrics.export(&s, &ch, &q.format)?;
    let ext = if q.format == "ultrastar" {
        "txt"
    } else if q.format == "elrc" {
        "lrc"
    } else {
        &q.format
    };
    let name = percent_encoding::utf8_percent_encode(
        &format!("{} - {}.{ext}", s.artist, s.title),
        percent_encoding::NON_ALPHANUMERIC,
    )
    .to_string();
    let mut h = HeaderMap::new();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_str(&mime).map_err(AppError::internal)?);
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!(
            "attachment; filename=\"lyrics.{ext}\"; filename*=UTF-8''{name}"
        ))
        .map_err(AppError::internal)?,
    );
    Ok((h, bytes).into_response())
}
#[derive(serde::Deserialize)]
pub struct Since {
    since: Option<f64>,
}
pub async fn leaderboard(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Q(q): Q<Since>,
) -> ApiResult<Json<Vec<Performance>>> {
    auth.reader()?;
    let me = auth.id().map(str::to_string);
    Ok(Json(
        app.db
            .read(move |c| {
                library::need(c, &id)?;
                performances::leaderboard(c, &id, me.as_deref(), q.since.unwrap_or(0.0))
            })
            .await?,
    ))
}
