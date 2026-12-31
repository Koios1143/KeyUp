//! The library: song package folders are the source of truth, and SQLite is a rebuildable index.
use crate::{
    db::{Db, enum_str},
    error::{ApiResult, AppError},
    search,
    util::{is_id, now_ms, write_atomic},
};
use kara_core::*;
use rusqlite::{Connection, OptionalExtension, Row, ToSql, params};
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};

pub fn dir(library: &Path, id: &str) -> ApiResult<PathBuf> {
    if is_id(id) { Ok(library.join(id)) } else { Err(AppError::not_found("song")) }
}
pub fn read_json<T: DeserializeOwned>(path: &Path) -> ApiResult<Option<T>> {
    match std::fs::read(path) {
        Ok(b) => serde_json::from_slice(&b)
            .map(Some)
            .map_err(|e| AppError::internal(format!("{}: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
pub fn write_json<T: serde::Serialize>(path: &Path, v: &T) -> ApiResult<()> {
    Ok(write_atomic(path, &serde_json::to_vec(v)?)?)
}

/// The outer layer of song.json: adds a version number for upgrading the format later.
#[derive(serde::Serialize)]
pub struct SongFile {
    pub version: u32,
    #[serde(flatten)]
    pub song: Song,
}

const COLS: &str = "json,play_count,last_played_at";
fn row(r: &Row) -> rusqlite::Result<Song> {
    let mut s: Song = serde_json::from_str(&r.get::<_, String>(0)?).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })?;
    s.play_count = r.get(1)?;
    s.last_played_at = r.get(2)?;
    Ok(s)
}
pub fn get(c: &Connection, id: &str) -> ApiResult<Option<Song>> {
    Ok(c.prepare_cached(&format!("SELECT {COLS} FROM songs WHERE id=?1"))?
        .query_row([id], row)
        .optional()?)
}
pub fn need(c: &Connection, id: &str) -> ApiResult<Song> {
    get(c, id)?.ok_or_else(|| AppError::not_found("song"))
}

/// Write to the index. The play count in the database is authoritative and is not overwritten by
/// song.json.
pub fn upsert(c: &Connection, s: &Song) -> ApiResult<()> {
    let ix = search::index(s);
    let sort = |reading: &Option<String>, folded: &str| {
        reading
            .as_deref()
            .map(search::fold)
            .filter(|x| !x.is_empty())
            .unwrap_or_else(|| folded.to_string())
    };
    c.prepare_cached("INSERT INTO songs(id,json,lang,difficulty,added_at,added_by,play_count,last_played_at,needs_review,sort_title,sort_artist,f_title,f_artist,f_extra,f_reading,f_initials,temporary,confirmed,away)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)
        ON CONFLICT(id) DO UPDATE SET json=excluded.json,lang=excluded.lang,difficulty=excluded.difficulty,added_at=excluded.added_at,added_by=excluded.added_by,
        needs_review=excluded.needs_review,sort_title=excluded.sort_title,sort_artist=excluded.sort_artist,f_title=excluded.f_title,f_artist=excluded.f_artist,
        f_extra=excluded.f_extra,f_reading=excluded.f_reading,f_initials=excluded.f_initials,temporary=excluded.temporary,confirmed=excluded.confirmed,away=excluded.away")?
        .execute(params![s.id, serde_json::to_string(s)?, enum_str(&s.lang), s.difficulty, s.added_at, s.added_by, s.play_count, s.last_played_at,
            s.quality.needs_review || s.quality.conflicts > 0, sort(&s.title_reading, &ix.title), sort(&s.artist_reading, &ix.artist), ix.title, ix.artist, ix.extra, ix.reading, ix.initials, s.temporary, s.confirmed, s.away])?;
    crate::backup::song_arrived(c, s)
}
pub fn mark_played(c: &Connection, id: &str) -> ApiResult<()> {
    c.execute(
        "UPDATE songs SET play_count=play_count+1,last_played_at=?2 WHERE id=?1",
        params![id, now_ms()],
    )?;
    Ok(())
}
/// A score was kept, also of a song that was ended early: that does not count as a play, but the song
/// was sung.
pub fn mark_sung(c: &Connection, id: &str, at: UnixMs) -> ApiResult<()> {
    c.execute(
        "UPDATE songs SET last_played_at=MAX(COALESCE(last_played_at,0),?2) WHERE id=?1",
        params![id, at],
    )?;
    Ok(())
}
/// Find an already imported online video and return the song id.
pub fn by_source(c: &Connection, platform: Platform, external_id: &str) -> ApiResult<Option<Id>> {
    Ok(c.prepare_cached("SELECT id FROM songs WHERE json_extract(json,'$.source.external_id')=?1 AND json_extract(json,'$.source.platform')=?2 AND temporary=0 ORDER BY away LIMIT 1")?
        .query_row(params![external_id, enum_str(&platform)], |r| r.get(0)).optional()?)
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct SongQuery {
    pub q: Option<String>,
    pub lang: Option<String>,
    pub sort: Option<String>,
    pub filter: Option<String>,
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}
#[derive(Debug, serde::Serialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
    pub total: u32,
}
impl<T> Page<T> {
    pub fn new(items: Vec<T>, offset: u32, total: u32) -> Self {
        let end = offset + items.len() as u32;
        Self {
            next_cursor: (end < total && !items.is_empty()).then(|| end.to_string()),
            items,
            total,
        }
    }
}
pub fn paging(limit: Option<u32>, cursor: &Option<String>) -> ApiResult<(u32, u32)> {
    let offset = match cursor.as_deref() {
        None | Some("") => 0,
        Some(c) => c.parse().map_err(|_| AppError::invalid("bad cursor"))?,
    };
    Ok((limit.unwrap_or(50).clamp(1, 200), offset))
}

pub fn list(c: &Connection, q: &SongQuery, me: Option<&str>) -> ApiResult<Page<Song>> {
    let (limit, offset) = paging(q.limit, &q.cursor)?;
    // One-off requests and songs the importer has not reviewed yet do not appear in the library.
    let mut wheres: Vec<String> = vec!["temporary=0".into(), "confirmed=1".into()];
    let mut args: Vec<Box<dyn ToSql>> = vec![];
    let terms = q.q.as_deref().map(search::terms).unwrap_or_default();
    if q.q.as_deref().is_some_and(|s| !s.trim().is_empty()) && terms.is_empty() {
        return Ok(Page::new(vec![], 0, 0));
    }
    for t in &terms {
        args.push(Box::new(search::like(t)));
        let n = args.len();
        // Initials match only at the start, so two letters do not hit a huge number of songs.
        args.push(Box::new(format!("% {}", &search::like(t)[1..])));
        let m = args.len();
        let zhuyin = if search::has_zhuyin(t) {
            args.push(Box::new(t.clone()));
            let z = args.len();
            format!(" OR zhuyin(f_title,?{z}) OR zhuyin(f_artist,?{z})")
        } else {
            String::new()
        };
        wheres.push(format!("(f_title LIKE ?{n} ESCAPE '\\' OR f_artist LIKE ?{n} ESCAPE '\\' OR f_reading LIKE ?{n} ESCAPE '\\' OR f_extra LIKE ?{n} ESCAPE '\\' OR (' '||f_initials) LIKE ?{m} ESCAPE '\\'{zhuyin})"));
    }
    if let Some(l) = q.lang.as_deref().filter(|l| !l.is_empty()) {
        let marks: Vec<String> = l
            .split(',')
            .take(10)
            .map(|x| {
                args.push(Box::new(x.to_string()));
                format!("?{}", args.len())
            })
            .collect();
        wheres.push(format!("lang IN ({})", marks.join(",")));
    }
    match q.filter.as_deref() {
        None | Some("") => {}
        Some("review") => wheres.push("needs_review=1".into()),
        Some(f @ ("favorites" | "unsung")) => {
            args.push(Box::new(me.ok_or_else(AppError::unauthorized)?.to_string()));
            let n = args.len();
            wheres.push(if f == "favorites" {
                format!("id IN (SELECT song_id FROM favorites WHERE profile_id=?{n})")
            } else {
                format!("id NOT IN (SELECT song_id FROM performances WHERE profile_id=?{n})")
            });
        }
        Some(_) => return Err(AppError::invalid("unknown filter")),
    }
    let mut order = match q.sort.as_deref() {
        None | Some("" | "added") => "added_at DESC",
        Some("recent") => "last_played_at IS NULL, last_played_at DESC, added_at DESC",
        Some("title") => "sort_title, sort_artist",
        Some("artist") => "sort_artist, sort_title",
        Some("played") => "play_count DESC, added_at DESC",
        Some("difficulty") => "difficulty IS NULL, difficulty, sort_title",
        Some(_) => return Err(AppError::invalid("unknown sort")),
    }
    .to_string();
    let filter = format!("WHERE {}", wheres.join(" AND "));
    let total: u32 = c
        .prepare_cached(&format!("SELECT COUNT(*) FROM songs {filter}"))?
        .query_row(rusqlite::params_from_iter(args.iter()), |r| r.get(0))?;
    // With search terms and no sort specified, rank exact title matches first, then prefixes, then
    // substrings.
    if q.sort.as_deref().is_none_or(str::is_empty) && !terms.is_empty() {
        let whole = terms.join(" ");
        args.push(Box::new(whole.clone()));
        let a = args.len();
        args.push(Box::new(search::like(&whole)[1..].to_string()));
        let b = args.len();
        args.push(Box::new(search::like(&whole)));
        let d = args.len();
        order = format!(
            "CASE WHEN f_title=?{a} THEN 0 WHEN f_title LIKE ?{b} ESCAPE '\\' THEN 1 WHEN f_artist=?{a} THEN 2 WHEN f_title LIKE ?{d} ESCAPE '\\' THEN 3 WHEN f_artist LIKE ?{d} ESCAPE '\\' THEN 4 ELSE 5 END, play_count DESC, sort_title"
        );
    }
    let mut st = c.prepare_cached(&format!(
        "SELECT {COLS} FROM songs {filter} ORDER BY {order}, id LIMIT {limit} OFFSET {offset}"
    ))?;
    let items = st
        .query_map(rusqlite::params_from_iter(args.iter()), row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Page::new(items, offset, total))
}

/// Marker file in the library folder. When an external drive is disconnected, an empty folder
/// appears at the same location; this file tells them apart.
const MARKER: &str = ".kara-library";
const LIBRARY_ID: &str = "library_id";
fn marker(library: &Path) -> Option<String> {
    std::fs::read_to_string(library.join(MARKER))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| is_id(s))
}
/// Delete a song package. Rename first, then delete: it disappears from the library at once even
/// while its files are still streaming.
pub fn drop_folder(library: &Path, id: &str) -> ApiResult<()> {
    let dir = dir(library, id)?;
    if !dir.exists() {
        return Ok(());
    }
    let trash = library.join(format!(".trash-{id}"));
    if std::fs::rename(&dir, &trash).is_ok() {
        let _ = std::fs::remove_dir_all(&trash);
        Ok(())
    } else {
        Ok(std::fs::remove_dir_all(&dir)?)
    }
}
/// The file is confirmed to not exist; lack of permission or a disk error does not count.
fn gone(p: &Path) -> bool {
    matches!(std::fs::metadata(p), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// Reread the song package and update the index; if the package does not exist, remove the index
/// entry and return None.
pub async fn reindex(db: &Db, library: &Path, id: &str) -> ApiResult<Option<Song>> {
    let d = dir(library, id)?;
    let (library, id) = (library.to_path_buf(), id.to_string());
    db.write(move |c| {
        let Some(mut s) = read_json::<Song>(&d.join("song.json"))? else {
            let ours = crate::db::meta_get(c, LIBRARY_ID)?
                .is_none_or(|i| marker(&library) == Some(i))
                && std::fs::read_dir(&library).is_ok();
            if !ours {
                return Err(AppError::internal("the library folder is not available"));
            }
            // Songs that live on a library host have no song package in the first place.
            if let Some(s) = get(c, &id)?.filter(|s| s.away) {
                return Ok(Some(s));
            }
            c.execute("DELETE FROM songs WHERE id=?1", [&id])?;
            return Ok(None);
        };
        if s.id != id {
            return Err(AppError::invalid("song.json id does not match its folder"));
        }
        s.away = false;
        // Old packages may lack byte counts; fill them in for the interface to show.
        for a in s.stems.values_mut().chain(s.video.iter_mut()).chain(s.cover.iter_mut()) {
            if a.bytes <= 0.0
                && let Ok(m) = std::fs::metadata(d.join(&a.path))
            {
                a.bytes = m.len() as f64;
            }
        }
        upsert(c, &s)?;
        get(c, &id)
    })
    .await
}
#[derive(Debug, Default)]
pub struct Scanned {
    pub songs: usize,
    pub removed: Vec<Id>,
}
/// Scan the whole library folder: add new packages and remove packages that are confirmed deleted.
/// Removing an index entry loses the play count and also drops the song from playlists, so nothing
/// is removed when a file cannot be read or the folder is missing, has become empty or has been
/// replaced by a different one.
/// `moved`: the user just changed the library location, so the new folder is authoritative.
pub async fn scan(db: &Db, library: &Path, moved: bool) -> ApiResult<Scanned> {
    let library = library.to_path_buf();
    db.write(move |c| {
        let mut seen = std::collections::HashSet::new();
        for e in std::fs::read_dir(&library)?.flatten() {
            let id = e.file_name().to_string_lossy().to_string();
            if !is_id(&id) {
                continue;
            }
            match read_json::<Song>(&e.path().join("song.json")) {
                Ok(Some(mut s)) if s.id == id => {
                    s.away = false;
                    upsert(c, &s)?;
                    seen.insert(id);
                }
                Ok(Some(_)) => tracing::warn!("skip {id}: song.json id does not match its folder"),
                Ok(None) => {}
                Err(_) => tracing::warn!("skip {id}: unreadable song.json"),
            }
        }
        let known: Vec<String> = c
            .prepare("SELECT id FROM songs WHERE away=0")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let missing: Vec<&String> = known.iter().filter(|i| !seen.contains(*i)).collect();
        let (stored, found) = (crate::db::meta_get(c, LIBRARY_ID)?, marker(&library));
        let same = if stored.is_some() && stored == found {
            true
        } else if moved || missing.is_empty() || (stored.is_none() && missing.len() < known.len()) {
            // On first use, when the user has changed the location, or when all songs are present:
            // accept that this is the folder.
            let id = found.clone().or(stored).unwrap_or_else(crate::util::new_id);
            let written = found.is_some()
                || write_atomic(&library.join(MARKER), id.as_bytes())
                    .inspect_err(|e| tracing::warn!("mark the library folder: {e}"))
                    .is_ok();
            if written {
                crate::db::meta_set(c, LIBRARY_ID, &id)?;
            }
            written
        } else {
            false
        };
        let gone: Vec<Id> = missing
            .into_iter()
            .filter(|i| gone(&library.join(i).join("song.json")))
            .cloned()
            .collect();
        let mut removed = vec![];
        if !gone.is_empty() {
            // Check once more that the folder is still there: the drive may have been unplugged
            // during the scan.
            if same && (moved || !seen.is_empty()) && std::fs::read_dir(&library).is_ok() {
                for id in &gone {
                    c.execute("DELETE FROM songs WHERE id=?1", [id])?;
                }
                removed = gone;
            } else {
                tracing::warn!(
                    "{} songs are missing in {}; keeping them, the drive may be disconnected",
                    gone.len(),
                    library.display()
                );
            }
        }
        Ok(Scanned { songs: seen.len(), removed })
    })
    .await
}

/// Fill in the melody contour and difficulty reasons for songs imported earlier, once each. The
/// difficulty number does not change; a song whose difficulty was set by hand gets no reasons,
/// because the reasons explain the computed difficulty.
pub async fn complete_songs(app: &crate::state::AppState) -> ApiResult<usize> {
    let old = app.db.read(|c| Ok(c.prepare("SELECT id FROM songs WHERE json_extract(json,'$.contour') IS NULL AND json_extract(json,'$.readiness.melody')=1")?.query_map([], |r| r.get::<_, Id>(0))?.collect::<Result<Vec<_>, _>>()?)).await?;
    let mut n = 0;
    for id in old {
        let file = dir(&app.library(), &id)?.join("chart.json");
        let Ok(Ok(Some(ch))) = tokio::task::spawn_blocking(move || read_json::<Chart>(&file)).await
        else {
            continue;
        };
        if !ch.notes.iter().any(|n| n.end_ms > n.start_ms) {
            continue;
        }
        let r = crate::api::songs::edit_song(app, &id, move |s| {
            s.contour = kara_dsp::contour(&ch, s.duration_ms);
            let own = kara_dsp::estimate_difficulty(&ch);
            if s.difficulty_parts.is_none() && s.difficulty.is_some_and(|d| (d - own).abs() < 0.01)
            {
                s.difficulty_parts = kara_dsp::difficulty_parts(&ch);
            }
        })
        .await;
        match r {
            Ok(_) => n += 1,
            Err(e) => tracing::warn!("complete {id}: {e}"),
        }
    }
    Ok(n)
}

/// How long a one-off request is kept after it leaves the queue, so it can be requested again.
const TEMPORARY_MS: f64 = 86_400_000.0;
/// Delete expired one-off requests.
pub async fn remove_expired(app: &crate::state::AppState, now: f64) -> ApiResult<usize> {
    let songs = app
        .db
        .read(|c| {
            Ok(c.prepare(&format!("SELECT {COLS} FROM songs WHERE temporary=1"))?
                .query_map([], row)?
                .collect::<Result<Vec<_>, _>>()?)
        })
        .await?;
    if songs.is_empty() {
        return Ok(0);
    }
    let busy: std::collections::HashSet<Id> = app
        .services
        .imports
        .jobs()
        .await
        .into_iter()
        .filter(crate::services::active)
        .filter_map(|j| j.song_id)
        .collect();
    let mut n = 0;
    for s in songs.into_iter().filter(|s| !busy.contains(&s.id)) {
        let seen = app
            .rooms
            .all()
            .iter()
            .filter_map(|r| r.lock().last_seen(&s.id, now))
            .chain([s.added_at])
            .chain(s.last_played_at)
            .fold(0.0, f64::max);
        if now - seen > TEMPORARY_MS {
            crate::api::songs::remove(app, &s.id).await?;
            n += 1;
        }
    }
    Ok(n)
}

/// The check before the editor saves.
/// Pasted lyrics: only the total size is checked here; the parser checks the number of lines and
/// the length of each. The limit is the same as the parser's.
pub fn check_lyrics(text: &str) -> ApiResult<()> {
    let max = kara_lyrics::formats::limits::MAX_BYTES;
    if text.len() > max {
        Err(AppError::invalid(format!("lyrics are too large, at most {} KB", max / 1024)))
    } else {
        Ok(())
    }
}
pub fn validate_chart(ch: &Chart, song: &Song) -> ApiResult<()> {
    let bad = |m: String| Err(AppError::invalid(m));
    if ch.song_id != song.id {
        return bad("chart.song_id does not match".into());
    }
    if ch.lines.len() > 5000
        || ch.notes.len() > 50_000
        || ch.beats_ms.len() > 50_000
        || ch.downbeats_ms.len() > 50_000
    {
        return bad("chart is too large".into());
    }
    if ch.lines.iter().flat_map(|l| &l.tokens).map(|t| t.text.chars().count()).sum::<usize>()
        > kara_lyrics::formats::limits::MAX_CHARS
    {
        return bad("chart is too large".into());
    }
    let max = song.duration_ms.saturating_add(60_000);
    let (mut ids, mut last) = (std::collections::HashSet::new(), 0);
    for (i, l) in ch.lines.iter().enumerate() {
        if !is_id(&l.id) || !ids.insert(&l.id) {
            return bad(format!("line {i}: missing or duplicate id"));
        }
        if l.start_ms > l.end_ms || l.end_ms > max {
            return bad(format!("line {i}: bad time range"));
        }
        // Both times being 0 means not yet timed; such a line may sit between timed lines.
        if (l.start_ms, l.end_ms) != (0, 0) {
            if l.start_ms < last {
                return bad(format!("line {i}: lines must be sorted by start_ms"));
            }
            last = l.start_ms;
        }
        if l.tokens.len() > 500 {
            return bad(format!("line {i}: too many tokens"));
        }
        if let Some(t) = l
            .tokens
            .iter()
            .position(|t| t.start_ms > t.end_ms || t.end_ms > max || t.text.chars().count() > 100)
        {
            return bad(format!("line {i} token {t}: bad time range or text"));
        }
    }
    for (i, n) in ch.notes.iter().enumerate() {
        if n.start_ms >= n.end_ms || n.end_ms > max || !(0.0..=127.0).contains(&n.midi) {
            return bad(format!("note {i}: bad time range or pitch"));
        }
        if let Some(l) = n.line {
            let Some(line) = ch.lines.get(l as usize) else {
                return bad(format!("note {i}: line out of range"));
            };
            if n.token.is_some_and(|t| t as usize >= line.tokens.len()) {
                return bad(format!("note {i}: token out of range"));
            }
        }
    }
    Ok(())
}
