//! 運算主機：把需要模型的匯入交給另一台電腦。
//!
//! `share` 是有顯示卡、替別人處理的那一側；`remote` 是現場、送出工作的那一側，`pool` 決定交給哪一台；
//! `library` 是歌曲存放在另一台時，兩邊的歌保持一致的部分；`sync` 把對方的歌單下載到這台。兩側都在同一個伺服器裡，各自預設關閉。
pub mod client;
pub mod library;
pub mod pool;
pub mod remote;
pub mod share;
pub mod sync;

use kara_core::*;
use serde::{Deserialize, Serialize};

/// 歌單裡的一首歌，用來判斷對方是否已經有了。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SongRef {
    pub id: Id,
    pub fingerprint: String,
    pub title: String,
    pub artist: String,
    pub duration_ms: u32,
    pub platform: Platform,
    pub external_id: Option<String>,
    /// 檔案總大小，`.kara` 大致相同。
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
/// 整個曲庫。`songs` 是空白代表和 `known` 相同，沒有變化。
#[derive(Debug, Serialize, Deserialize)]
pub struct SongList {
    pub rev: String,
    pub songs: Option<Vec<SharedSong>>,
    /** 正在處理的歌：暫時不列，但沒有刪除 */
    #[serde(default)]
    pub busy: Vec<Id>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct SharedSong {
    pub song: Song,
    pub rev: String,
    pub bytes: f64,
}
/// 存進歌曲庫的結果。那台已有同一首時，回傳原本那一首。
#[derive(Debug, Serialize, Deserialize)]
pub struct Stored {
    pub id: Id,
    pub rev: String,
}
/// 歌曲內容的版本：歌曲資料與譜面改過就不同，和加入時間、演唱次數無關。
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
/// 這台伺服器的編號，用來認出新歌是不是又繞回自己。
pub fn server_id(c: &rusqlite::Connection) -> crate::error::ApiResult<Id> {
    if let Some(i) = crate::db::meta_get(c, "server_id")?.filter(|i| crate::util::is_id(i)) {
        return Ok(i);
    }
    let i = crate::util::new_id();
    crate::db::meta_set(c, "server_id", &i)?;
    Ok(i)
}
/// 新歌最多經過幾台主機。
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
