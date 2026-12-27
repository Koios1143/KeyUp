//! Kugou – unofficial public endpoints, no account.

use super::{LyricProvider, candidate, crypto::decrypt_krc, http::Http};
use crate::{
    error::{LyricsError, Result},
    formats::{self, LyricFormat},
    types::{RawLyrics, SongQuery},
};
use async_trait::async_trait;
use kara_core::{LyricCandidate, LyricOrigin};
use serde_json::Value;

pub struct Kugou {
    http: Http,
}

impl Kugou {
    pub fn new(http: Http) -> Self {
        Self { http }
    }

    async fn songs(&self, phrase: &str) -> Result<Vec<LyricCandidate>> {
        let query = [
            ("format", "json"),
            ("keyword", phrase),
            ("page", "1"),
            ("pagesize", "12"),
            ("showtype", "1"),
        ];
        let v: Value = self
            .http
            .json(
                self.http
                    .client()
                    .get("https://mobileservice.kugou.com/api/v3/search/song")
                    .query(&query),
            )
            .await?;
        let Some(list) = v["data"]["info"].as_array() else {
            return Err(LyricsError::Protocol(format!(
                "search errcode {:?}",
                v["errcode"].as_i64()
            )));
        };
        Ok(list
            .iter()
            .filter_map(|s| {
                let mut title = text(&s["songname"])?;
                if let Some(o) = text(&s["othername"]) {
                    title = format!("{title} ({o})");
                }
                let artist = text(&s["singername"]).unwrap_or_default().replace('、', " / ");
                Some(candidate(
                    LyricOrigin::Kugou,
                    text(&s["hash"])?.to_lowercase(),
                    title,
                    artist,
                    s["duration"].as_u64().map(|d| (d * 1000) as u32),
                ))
            })
            .collect())
    }
}

/// Ids and codes arrive as strings or numbers depending on the endpoint's mood.
fn text(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::to_string)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
        .filter(|s| !s.is_empty())
}

#[async_trait]
impl LyricProvider for Kugou {
    fn origin(&self) -> LyricOrigin {
        LyricOrigin::Kugou
    }

    async fn search(&self, q: &SongQuery) -> Result<Vec<LyricCandidate>> {
        super::search_phrases(q, |p| async move { self.songs(&p).await }).await
    }

    fn searches_text(&self) -> bool {
        true
    }

    /// The ordinary song search also looks inside lyrics.
    async fn search_text(&self, phrase: &str) -> Result<Vec<LyricCandidate>> {
        self.songs(phrase).await
    }

    async fn fetch(&self, id: &str) -> Result<RawLyrics> {
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(LyricsError::NotFound);
        }
        let c = self.http.client();
        let v: Value = self
            .http
            .json(c.get("https://lyrics.kugou.com/search").query(&[
                ("ver", "1"),
                ("man", "yes"),
                ("client", "pc"),
                ("keyword", ""),
                ("hash", id),
            ]))
            .await?;
        // `proposal` is the service's own pick.
        let list = v["candidates"].as_array().cloned().unwrap_or_default();
        let pick = text(&v["proposal"])
            .and_then(|p| list.iter().find(|c| text(&c["id"]).as_deref() == Some(&p)))
            .or(list.first())
            .ok_or(LyricsError::NotFound)?;
        let (lid, key) = (
            text(&pick["id"]).ok_or(LyricsError::NotFound)?,
            text(&pick["accesskey"]).ok_or(LyricsError::NotFound)?,
        );
        let d: Value = self
            .http
            .json(c.get("https://lyrics.kugou.com/download").query(&[
                ("ver", "1"),
                ("client", "pc"),
                ("id", &lid),
                ("accesskey", &key),
                ("fmt", "krc"),
                ("charset", "utf8"),
            ]))
            .await?;
        let content =
            d["content"].as_str().filter(|c| !c.is_empty()).ok_or(LyricsError::NotFound)?;
        let mut raw = if d["fmt"].as_str() == Some("lrc") {
            use base64::{Engine, engine::general_purpose::STANDARD};
            let b = STANDARD.decode(content).map_err(|e| LyricsError::Protocol(e.to_string()))?;
            formats::parse_auto(&String::from_utf8_lossy(&b))?
        } else {
            formats::parse(&decrypt_krc(content)?, LyricFormat::Krc)?
        };
        raw.origin = LyricOrigin::Kugou;
        raw.external_id = Some(id.to_string());
        Ok(raw)
    }
}
