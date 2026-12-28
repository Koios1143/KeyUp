//! Data access for playlists. An item may first point to an import job still in progress, and
//! automatically becomes a playable song when it finishes.
use crate::{
    error::{ApiResult, AppError},
    profiles,
    util::{clean_text, new_id, now_ms},
};
use kara_core::*;
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::HashSet;

const MAX_LISTS: u32 = 500;
pub const MAX_ITEMS: u32 = 2000;

pub fn name_ok(s: &str) -> ApiResult<String> {
    let n = clean_text(s, 80);
    if n.is_empty() { Err(AppError::invalid("name must be 1-80 characters")) } else { Ok(n) }
}
fn owns(l: &Playlist, me: Option<&Profile>) -> bool {
    l.owner.as_ref().is_some_and(|o| me.is_some_and(|m| m.id == o.id))
}
pub fn can_view(l: &Playlist, me: Option<&Profile>) -> bool {
    l.shared || owns(l, me)
}
/// Rename, share, delete. The server owner can also manage shared playlists.
pub fn can_manage(l: &Playlist, me: Option<&Profile>) -> bool {
    owns(l, me) || (l.shared && me.is_some_and(|m| m.role == Role::Owner))
}
/// Add, remove and reorder songs.
pub fn can_edit(l: &Playlist, me: Option<&Profile>) -> bool {
    can_manage(l, me) || (l.shared && l.collaborative && me.is_some_and(|m| m.role != Role::Guest))
}

// Items whose song is no longer in the library and has no job processing it are hidden; they
// reappear when the library folder is reconnected.
const HEAD: &str = "SELECT p.id,p.name,p.owner,p.shared,p.collaborative,p.created_at,p.updated_at,
    COUNT(i.id) FILTER (WHERE s.id IS NOT NULL OR i.job IS NOT NULL), COALESCE(SUM(json_extract(s.json,'$.readiness.playable')),0), COALESCE(SUM(json_extract(s.json,'$.duration_ms')),0.0),
    (SELECT json_group_array(json_object('song_id',id,'path',path,'color',color)) FROM (SELECT x.id,json_extract(x.json,'$.cover.path') path,json_extract(x.json,'$.color') color FROM playlist_items y JOIN songs x ON x.id=y.song_id WHERE y.playlist_id=p.id ORDER BY y.pos,y.id LIMIT 4))
    FROM playlists p LEFT JOIN playlist_items i ON i.playlist_id=p.id LEFT JOIN songs s ON s.id=i.song_id";
type Head = (Playlist, Option<Id>);
fn head(r: &Row) -> rusqlite::Result<Head> {
    Ok((
        Playlist {
            covers: serde_json::from_str(&r.get::<_, String>(10)?).unwrap_or_default(),
            id: r.get(0)?,
            name: r.get(1)?,
            owner: None,
            shared: r.get(3)?,
            collaborative: r.get(4)?,
            items: vec![],
            created_at: r.get(5)?,
            updated_at: r.get(6)?,
            count: r.get(7)?,
            ready: r.get(8)?,
            duration_ms: r.get(9)?,
        },
        r.get(2)?,
    ))
}
fn with_owner(c: &Connection, (mut l, owner): Head) -> ApiResult<Playlist> {
    if let Some(o) = owner {
        l.owner = profiles::get(c, &o)?;
    }
    Ok(l)
}

/// The visible playlists, most recently updated first, without contents.
pub fn list(c: &Connection, me: Option<&str>) -> ApiResult<Vec<Playlist>> {
    let heads = c
        .prepare_cached(&format!(
            "{HEAD} WHERE p.shared=1 OR p.owner=?1 GROUP BY p.id ORDER BY p.updated_at DESC"
        ))?
        .query_map([me], head)?
        .collect::<Result<Vec<_>, _>>()?;
    heads.into_iter().map(|h| with_owner(c, h)).collect()
}
pub fn get_head(c: &Connection, id: &str) -> ApiResult<Playlist> {
    let h = c
        .prepare_cached(&format!("{HEAD} WHERE p.id=?1 GROUP BY p.id"))?
        .query_row([id], head)
        .optional()?
        .ok_or_else(|| AppError::not_found("playlist"))?;
    with_owner(c, h)
}
fn item(r: &Row) -> rusqlite::Result<PlaylistItem> {
    let mut song: Option<Song> =
        r.get::<_, Option<String>>(5)?.and_then(|j| serde_json::from_str(&j).ok());
    if let Some(s) = &mut song {
        (s.play_count, s.last_played_at) = (r.get(6)?, r.get(7)?);
    }
    Ok(PlaylistItem {
        id: r.get(0)?,
        key: r.get(1)?,
        added_by: r.get(2)?,
        added_at: r.get(3)?,
        job: r.get::<_, Option<String>>(4)?.and_then(|j| serde_json::from_str(&j).ok()),
        song,
    })
}
/// Includes all contents.
pub fn get(c: &Connection, id: &str) -> ApiResult<Playlist> {
    let mut l = get_head(c, id)?;
    l.items = c.prepare_cached("SELECT i.id,i.key,i.added_by,i.added_at,i.job,s.json,s.play_count,s.last_played_at FROM playlist_items i LEFT JOIN songs s ON s.id=i.song_id
        WHERE i.playlist_id=?1 AND (s.id IS NOT NULL OR i.job IS NOT NULL) ORDER BY i.pos,i.id")?.query_map([id], item)?.collect::<Result<_, _>>()?;
    Ok(l)
}

pub fn create(
    c: &Connection,
    owner: &str,
    name: &str,
    shared: bool,
    collaborative: bool,
) -> ApiResult<Id> {
    let n: u32 =
        c.query_row("SELECT COUNT(*) FROM playlists WHERE owner=?1", [owner], |r| r.get(0))?;
    if n >= MAX_LISTS {
        return Err(AppError::conflict("too many playlists"));
    }
    let (id, now) = (new_id(), now_ms());
    c.execute("INSERT INTO playlists(id,name,owner,shared,collaborative,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?6)", params![id, name_ok(name)?, owner, shared || collaborative, collaborative, now])?;
    Ok(id)
}
pub fn touch(c: &Connection, id: &str) -> ApiResult<()> {
    c.execute("UPDATE playlists SET updated_at=?2 WHERE id=?1", params![id, now_ms()])?;
    Ok(())
}
fn insert(
    c: &Connection,
    list: &str,
    song: Option<&str>,
    job: Option<&ImportJob>,
    key: Option<i32>,
    by: &str,
) -> ApiResult<Id> {
    let (n, pos): (u32, i64) = c.query_row(
        "SELECT COUNT(*),COALESCE(MAX(pos),0)+1 FROM playlist_items WHERE playlist_id=?1",
        [list],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if n >= MAX_ITEMS {
        return Err(AppError::conflict("playlist is full"));
    }
    let id = new_id();
    let json = job.map(serde_json::to_string).transpose()?;
    c.execute("INSERT INTO playlist_items(id,playlist_id,pos,song_id,job_id,job,key,added_by,added_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)", params![id, list, pos, song, job.map(|j| &j.id), json, key, by, now_ms()])?;
    touch(c, list)?;
    Ok(id)
}
pub fn add_song(
    c: &Connection,
    list: &str,
    song: &str,
    key: Option<i32>,
    by: &str,
) -> ApiResult<Id> {
    crate::library::need(c, song)?;
    insert(c, list, Some(song), None, key.map(|k| k.clamp(-12, 12)), by)
}
pub fn add_job(c: &Connection, list: &str, job: &ImportJob, by: &str) -> ApiResult<Id> {
    insert(c, list, job.song_id.as_deref(), Some(job), None, by)
}
/// Arrange according to `order`; items not listed keep their original order and go after (someone
/// may have just added them).
pub fn reorder(c: &Connection, list: &str, order: &[Id]) -> ApiResult<()> {
    let have: Vec<Id> = c
        .prepare_cached("SELECT id FROM playlist_items WHERE playlist_id=?1 ORDER BY pos,id")?
        .query_map([list], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let known: HashSet<&Id> = have.iter().collect();
    let mut seen = HashSet::new();
    if let Some(x) = order.iter().find(|x| !known.contains(x) || !seen.insert(*x)) {
        return Err(AppError::invalid(format!("unknown or repeated item {x}")));
    }
    let mut set = c.prepare_cached("UPDATE playlist_items SET pos=?2 WHERE id=?1")?;
    for (n, id) in order.iter().chain(have.iter().filter(|x| !seen.contains(x))).enumerate() {
        set.execute(params![id, n as i64])?;
    }
    touch(c, list)
}

/// The jobs behind items that are not finished yet.
pub fn open_jobs(c: &Connection) -> ApiResult<Vec<ImportJob>> {
    let v = c
        .prepare("SELECT DISTINCT job FROM playlist_items WHERE job IS NOT NULL")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v.iter().filter_map(|j| serde_json::from_str(j).ok()).collect())
}
/// Write a job's new state into playlist items and return the playlists that changed.
pub fn job_changed(c: &Connection, j: &ImportJob) -> ApiResult<Vec<Id>> {
    let lists: Vec<Id> = c
        .prepare_cached("SELECT DISTINCT playlist_id FROM playlist_items WHERE job_id=?1")?
        .query_map([&j.id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    match j.state {
        // Cancelled without producing a song: the item has nothing to sing, so remove it.
        JobState::Cancelled => {
            c.execute("DELETE FROM playlist_items WHERE job_id=?1 AND (song_id IS NULL OR song_id NOT IN (SELECT id FROM songs))", [&j.id])?;
            c.execute("UPDATE playlist_items SET job_id=NULL,job=NULL WHERE job_id=?1", [&j.id])?;
        }
        JobState::Done => {
            c.execute("UPDATE playlist_items SET song_id=COALESCE(?2,song_id),job_id=NULL,job=NULL WHERE job_id=?1", params![j.id, j.song_id])?;
        }
        _ => {
            c.execute(
                "UPDATE playlist_items SET song_id=COALESCE(?2,song_id),job=?3 WHERE job_id=?1",
                params![j.id, j.song_id, serde_json::to_string(j)?],
            )?;
        }
    }
    for l in &lists {
        touch(c, l)?;
    }
    Ok(lists)
}
