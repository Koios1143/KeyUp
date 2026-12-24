//! 運算主機：把需要模型的匯入交給另一台電腦。
//!
//! `share` 是有顯示卡、替別人處理的那一側；`remote` 是現場、送出工作的那一側；
//! `sync` 把對方的歌單下載到這台。兩側都在同一個伺服器裡，各自預設關閉。
pub mod client;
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
        let key = format!("{}\n{}\n{}\n{}", s.id, s.title.trim().to_lowercase(), s.artist.trim().to_lowercase(), s.duration_ms / 1000);
        Self { id: s.id.clone(), fingerprint: crate::util::sha256_hex(key.as_bytes()), title: s.title.clone(), artist: s.artist.clone(), duration_ms: s.duration_ms, platform: s.source.platform, external_id: s.source.external_id.clone(), bytes }
    }
}
#[derive(Debug, Serialize, Deserialize)]
pub struct SharedPlaylist { pub id: Id, pub name: String, pub count: u32 }
#[derive(Debug, Serialize, Deserialize)]
pub struct PairRequest { pub code: String, pub name: String }
#[derive(Serialize, Deserialize)]
pub struct Paired { pub token: String }
