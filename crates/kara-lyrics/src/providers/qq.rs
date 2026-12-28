//! QQ Music – unofficial public endpoints, no account.

use super::{LyricProvider, candidate, crypto::decrypt_qrc, http::Http};
use crate::{
    error::{LyricsError, Result},
    formats::{self, qrc::unwrap_xml},
    types::{RawLyrics, SongQuery},
};
use async_trait::async_trait;
use kara_core::{LyricCandidate, LyricOrigin};
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

static FIELD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<(content|contentts|contentroma)\b[^>]*>\s*(?:<!\[CDATA\[)?\s*(.*?)\s*(?:\]\]>)?\s*</(?:content|contentts|contentroma)>").expect("qq field")
});

pub struct Qq {
    http: Http,
}

impl Qq {
    pub fn new(http: Http) -> Self {
        Self { http }
    }

    async fn search_once(&self, phrase: &str, method: &str) -> Result<Vec<Value>> {
        // With fewer parameters the endpoint answers with an empty list.
        let body = json!({"req": {"module": "music.search.SearchCgiService", "method": method, "param": {
            "query": phrase, "search_type": 0, "page_num": 1, "num_per_page": 12, "grp": 1, "highlight": 0, "searchid": "", "nqc_flag": 0,
            "sin": 0, "ein": 30, "cat": 2, "remoteplace": "", "multi_zhida": 1, "sem": 0 }}});
        let v: Value = self
            .http
            .json(
                self.http
                    .client()
                    .post("https://u.y.qq.com/cgi-bin/musicu.fcg")
                    .body(body.to_string()),
            )
            .await?;
        match v["req"]["code"].as_i64() {
            Some(0) => {}
            // 2001: refused for now
            Some(2001) => return Err(LyricsError::RateLimited(None)),
            c => return Err(LyricsError::Protocol(format!("search code {c:?}"))),
        }
        let b = &v["req"]["data"]["body"];
        Ok(b["song"]["list"].as_array().or(b["item_song"].as_array()).cloned().unwrap_or_default())
    }
}

#[async_trait]
impl LyricProvider for Qq {
    fn origin(&self) -> LyricOrigin {
        LyricOrigin::Qq
    }

    async fn search(&self, q: &SongQuery) -> Result<Vec<LyricCandidate>> {
        super::search_phrases(q, |p| async move {
            for method in ["DoSearchForQQMusicDesktop", "DoSearchForQQMusicMobile"] {
                let list = self.search_once(&p, method).await?;
                if list.is_empty() {
                    continue;
                }
                return Ok(list
                    .iter()
                    .filter_map(|s| {
                        let artist = s["singer"]
                            .as_array()?
                            .iter()
                            .filter_map(|a| a["name"].as_str())
                            .collect::<Vec<_>>()
                            .join(" / ");
                        let title = s["title"].as_str().or(s["name"].as_str())?.to_string();
                        Some(candidate(
                            LyricOrigin::Qq,
                            s["id"].as_u64()?.to_string(),
                            title,
                            artist,
                            s["interval"].as_u64().map(|d| (d * 1000) as u32),
                        ))
                    })
                    .collect());
            }
            Ok(Vec::new())
        })
        .await
    }

    async fn fetch(&self, id: &str) -> Result<RawLyrics> {
        let id: u64 = id.parse().map_err(|_| LyricsError::NotFound)?;
        let form = [
            ("version", "15".to_string()),
            ("miniversion", "82".into()),
            ("lrctype", "4".into()),
            ("musicid", id.to_string()),
        ];
        let text = self
            .http
            .text(
                self.http
                    .client()
                    .post("https://c.y.qq.com/qqmusic/fcgi-bin/lyric_download.fcg")
                    .header("Referer", "https://c.y.qq.com/")
                    .form(&form),
            )
            .await?;
        let mut raw = None;
        let mut trans = None;
        let mut roman = None;
        for c in FIELD.captures_iter(&text) {
            if c[2].is_empty() {
                continue;
            }
            // Songs without word timing come as plain LRC.
            let body = if c[2].bytes().all(|b| b.is_ascii_hexdigit()) {
                unwrap_xml(&decrypt_qrc(&c[2])?)
            } else {
                c[2].to_string()
            };
            let parsed = formats::parse_auto(&body);
            match &c[1] {
                "content" => raw = Some(parsed?),
                "contentts" => trans = parsed.ok(),
                _ => roman = parsed.ok(),
            }
        }
        let mut raw = raw.ok_or(LyricsError::NotFound)?;
        if let Some(t) = trans {
            formats::attach_translation(&mut raw, &t, "zh-Hans");
        }
        if let Some(t) = roman {
            formats::attach_roman(&mut raw, &t);
        }
        raw.origin = LyricOrigin::Qq;
        raw.external_id = Some(id.to_string());
        Ok(raw)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn fields() {
        let t =
            "<content timetag=\"1\"><![CDATA[AB12]]></content><contentts><![CDATA[]]></contentts>";
        let v: Vec<_> =
            super::FIELD.captures_iter(t).map(|c| (c[1].to_string(), c[2].to_string())).collect();
        assert_eq!(v, [("content".into(), "AB12".into()), ("contentts".into(), String::new())]);
    }
}
