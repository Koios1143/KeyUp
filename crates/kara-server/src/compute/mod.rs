//! Compute host: hands imports that need models to another computer.
//!
//! `share` is the side with a graphics card that processes for others; `remote` is the on-site side
//! that sends jobs, and `pool` decides which host gets them; `library` keeps the songs of both
//! sides consistent when songs are stored on another machine; `sync` downloads the other side's
//! playlists to this machine. Both sides live in the same server, each off by default.
pub mod client;
pub mod library;
pub mod pool;
pub mod remote;
pub mod share;
pub mod sync;

use kara_core::*;
use serde::{Deserialize, Serialize};

/// A song in a playlist, used to tell whether the other side already has it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SongRef {
    pub id: Id,
    pub fingerprint: String,
    pub title: String,
    pub artist: String,
    pub duration_ms: u32,
    pub platform: Platform,
    pub external_id: Option<String>,
    /// Total file size, about the same as the `.kara`.
    pub bytes: f64,
}
impl SongRef {
    pub fn of(s: &Song) -> Self {
        let bytes = s.stems.values().chain(&s.video).chain(&s.cover).map(|a| a.bytes).sum();
        let key = format!(
            "{}\n{}\n{}\n{}",
            s.id,
            s.title.trim().to_lowercase(),
            s.artist.trim().to_lowercase(),
            s.duration_ms / 1000
        );
        Self {
            id: s.id.clone(),
            fingerprint: crate::util::sha256_hex(key.as_bytes()),
            title: s.title.clone(),
            artist: s.artist.clone(),
            duration_ms: s.duration_ms,
            platform: s.source.platform,
            external_id: s.source.external_id.clone(),
            bytes,
        }
    }
}
#[derive(Debug, Serialize, Deserialize)]
pub struct SharedPlaylist {
    pub id: Id,
    pub name: String,
    pub count: u32,
}
/// The whole library. An empty `songs` means it is the same as `known`, with no changes.
#[derive(Debug, Serialize, Deserialize)]
pub struct SongList {
    pub rev: String,
    pub songs: Option<Vec<SharedSong>>,
    /** Songs being processed: not listed for now, but not deleted. */
    #[serde(default)]
    pub busy: Vec<Id>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct SharedSong {
    pub song: Song,
    pub rev: String,
    pub bytes: f64,
}
/// The result of saving into the song library. When that machine already has the same song, the
/// existing one is returned.
#[derive(Debug, Serialize, Deserialize)]
pub struct Stored {
    pub id: Id,
    pub rev: String,
}
/// Revision of a song's content: differs when the song data or chart changes, unrelated to the time
/// added or the play count.
pub fn revision(dir: &std::path::Path) -> crate::error::ApiResult<String> {
    let mut v: serde_json::Value = crate::library::read_json(&dir.join("song.json"))?
        .ok_or_else(|| crate::error::AppError::not_found("song"))?;
    if let Some(o) = v.as_object_mut() {
        for k in [
            "added_at",
            "added_by",
            "play_count",
            "last_played_at",
            "temporary",
            "confirmed",
            "away",
        ] {
            o.remove(k);
        }
    }
    let mut b = serde_json::to_vec(&v)?;
    match std::fs::read(dir.join("chart.json")) {
        Ok(c) => b.extend(c),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    Ok(crate::util::sha256_hex(&b)[..16].into())
}
/// The id of this server, used to recognize whether a new song has looped back to itself.
pub fn server_id(c: &rusqlite::Connection) -> crate::error::ApiResult<Id> {
    if let Some(i) = crate::db::meta_get(c, "server_id")?.filter(|i| crate::util::is_id(i)) {
        return Ok(i);
    }
    let i = crate::util::new_id();
    crate::db::meta_set(c, "server_id", &i)?;
    Ok(i)
}
/// The maximum number of hosts a new song can pass through.
pub const MAX_HOPS: usize = 4;
#[derive(Debug, Serialize, Deserialize)]
pub struct PairRequest {
    pub code: String,
    pub name: String,
}
#[derive(Serialize, Deserialize)]
pub struct Paired {
    pub token: String,
}
