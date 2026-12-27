//! NetEase Cloud Music – unofficial public endpoints, no account.

use super::{LyricProvider, candidate, http::Http};
use crate::{
    error::{LyricsError, Result},
    formats::{self, LyricFormat},
    types::{RawLyrics, SongQuery},
};
use async_trait::async_trait;
use kara_core::{LyricCandidate, LyricOrigin};
use serde_json::Value;

const BASE: &str = "https://music.163.com";

pub struct Netease {
    http: Http,
}

impl Netease {
    pub fn new(http: Http) -> Self {
        Self { http }
    }

    /// `kind`: 1 = names, 1006 = lyric text.
    async fn songs(&self, phrase: &str, kind: &str) -> Result<Vec<LyricCandidate>> {
        let form = [("s", phrase), ("type", kind), ("limit", "12"), ("offset", "0")];
        let v: Value = self
            .http
            .json(self.http.client().post(format!("{BASE}/api/cloudsearch/pc")).form(&form))
            .await?;
        check(&v)?;
        let songs = v["result"]["songs"].as_array().map(Vec::as_slice).unwrap_or_default();
        Ok(songs
            .iter()
            .filter_map(|s| {
                let artist = s["ar"]
                    .as_array()?
                    .iter()
                    .filter_map(|a| a["name"].as_str())
                    .collect::<Vec<_>>()
                    .join(" / ");
                let mut title = s["name"].as_str()?.to_string();
                // Translated or subtitle names help matching.
                if let Some(t) = s["tns"]
                    .as_array()
                    .into_iter()
                    .chain(s["alia"].as_array())
                    .flatten()
                    .filter_map(Value::as_str)
                    .next()
                {
                    title = format!("{title} ({t})");
                }
                Some(candidate(
                    LyricOrigin::Netease,
                    s["id"].as_u64()?.to_string(),
                    title,
                    artist,
                    s["dt"].as_u64().map(|d| d as u32),
                ))
            })
            .collect())
    }
}

fn check(v: &Value) -> Result<()> {
    match v["code"].as_i64() {
        Some(200) => Ok(()),
        Some(c @ (301 | 401 | 403 | -460 | -462)) => {
            Err(LyricsError::Protocol(format!("access refused, code {c}")))
        }
        Some(405 | 429) => Err(LyricsError::RateLimited(None)),
        c => Err(LyricsError::Protocol(format!("code {c:?}"))),
    }
}

#[async_trait]
impl LyricProvider for Netease {
    fn origin(&self) -> LyricOrigin {
        LyricOrigin::Netease
    }

    async fn search(&self, q: &SongQuery) -> Result<Vec<LyricCandidate>> {
        super::search_phrases(q, |p| async move { self.songs(&p, "1").await }).await
    }

    fn searches_text(&self) -> bool {
        true
    }

    async fn search_text(&self, phrase: &str) -> Result<Vec<LyricCandidate>> {
        self.songs(phrase, "1006").await
    }

    async fn fetch(&self, id: &str) -> Result<RawLyrics> {
        let id: u64 = id.parse().map_err(|_| LyricsError::NotFound)?;
        let url = format!(
            "{BASE}/api/song/lyric/v1?id={id}&cp=false&lv=0&kv=0&tv=0&rv=0&yv=0&ytv=0&yrv=0"
        );
        let v: Value = self.http.json(self.http.client().get(url)).await?;
        check(&v)?;
        let get = |k: &str| v[k]["lyric"].as_str().filter(|s| !s.trim().is_empty());
        let lrc = get("lrc").map(lrc_with_credits);
        let mut raw = match (
            get("yrc")
                .and_then(|y| formats::parse(y, LyricFormat::Yrc).ok())
                .filter(|r| !r.lines.is_empty()),
            &lrc,
        ) {
            (Some(y), _) => y,
            (None, Some(Ok(l))) => l.clone(),
            (None, Some(Err(_))) => formats::parse(get("lrc").unwrap_or(""), LyricFormat::Plain)?,
            (None, None)
                if v["nolyric"].as_bool() == Some(true)
                    || v["pureMusic"].as_bool() == Some(true) =>
            {
                RawLyrics { instrumental: true, ..Default::default() }
            }
            (None, None) => return Err(LyricsError::NotFound),
        };
        let word = raw.sync == crate::SyncLevel::Word;
        let first = |a: &str, b: &str| {
            if word { get(a).or(get(b)) } else { get(b) }
                .and_then(|t| formats::parse(t, LyricFormat::Lrc).ok())
        };
        if let Some(t) = first("ytlrc", "tlyric") {
            formats::attach_translation(&mut raw, &t, "zh-Hans");
        }
        if let Some(t) = first("yromalrc", "romalrc") {
            formats::attach_roman(&mut raw, &t);
        }
        raw.origin = LyricOrigin::Netease;
        raw.external_id = Some(id.to_string());
        Ok(raw)
    }
}

/// NetEase LRC can start with JSON rows holding credits.
fn lrc_with_credits(s: &str) -> Result<RawLyrics> {
    let (json, rest): (Vec<&str>, Vec<&str>) =
        s.lines().partition(|l| l.trim_start().starts_with('{'));
    let mut raw = formats::parse(&rest.join("\n"), LyricFormat::Lrc)?;
    for l in json {
        formats::yrc::json_credit(&mut raw, l.trim());
    }
    Ok(raw)
}
