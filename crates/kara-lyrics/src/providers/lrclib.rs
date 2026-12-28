//! LRCLIB – open lyrics database, <https://lrclib.net/docs>.

use super::{LyricProvider, candidate, http::Http, preview};
use crate::{
    error::{LyricsError, Result},
    formats::{
        self, LyricFormat,
        limits::{self, MAX_BYTES},
    },
    types::{RawLine, RawLyrics, RawWord, SongQuery},
};
use async_trait::async_trait;
use kara_core::{LyricCandidate, LyricOrigin};
use serde::Deserialize;
use std::{collections::VecDeque, sync::Mutex, time::Duration};
use tokio::{sync::Mutex as AsyncMutex, time::Instant};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    id: u64,
    #[serde(default)]
    track_name: String,
    #[serde(default)]
    artist_name: String,
    album_name: Option<String>,
    duration: Option<f64>,
    #[serde(default)]
    instrumental: bool,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
    /// YAML with word timing, newer than the LRC fields.
    lyricsfile: Option<String>,
    #[serde(default)]
    has_word_sync: bool,
}

pub struct Lrclib {
    http: Http,
    base: String,
    /// Search already returns the lyrics; keep them so picking one costs no request.
    recent: Mutex<VecDeque<Record>>,
    next: AsyncMutex<Instant>,
}

impl Lrclib {
    pub fn new(http: Http) -> Self {
        Self {
            http,
            base: "https://lrclib.net".into(),
            recent: Mutex::default(),
            next: AsyncMutex::new(Instant::now()),
        }
    }

    /// One request at a time, at least 250 ms apart: this is a free community service.
    async fn get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T> {
        let mut next = self.next.lock().await;
        tokio::time::sleep_until(*next).await;
        let r = self
            .http
            .json(self.http.client().get(format!("{}{path}", self.base)).query(query))
            .await;
        *next = Instant::now() + Duration::from_millis(250);
        r
    }

    fn remember(&self, rs: &[Record]) {
        if let Ok(mut c) = self.recent.lock() {
            for r in rs {
                c.retain(|x| x.id != r.id);
                c.push_back(r.clone());
            }
            while c.len() > 80 {
                c.pop_front();
            }
        }
    }
}

#[async_trait]
impl LyricProvider for Lrclib {
    fn origin(&self) -> LyricOrigin {
        LyricOrigin::Lrclib
    }

    async fn search(&self, q: &SongQuery) -> Result<Vec<LyricCandidate>> {
        super::search_phrases(q, |p| async move {
            let rs: Vec<Record> = self.get("/api/search", &[("q", p)]).await?;
            self.remember(&rs);
            Ok(rs
                .into_iter()
                .filter(|r| r.instrumental || r.synced_lyrics.is_some() || r.plain_lyrics.is_some())
                .map(|r| {
                    let raw = parse(&r).unwrap_or_default();
                    let mut c = candidate(
                        LyricOrigin::Lrclib,
                        r.id.to_string(),
                        r.track_name,
                        r.artist_name,
                        r.duration.map(|d| (d * 1000.0) as u32),
                    );
                    c.has_line_sync = r.synced_lyrics.is_some();
                    c.has_word_sync = r.has_word_sync;
                    c.preview = preview(&raw);
                    c
                })
                .collect())
        })
        .await
    }

    async fn fetch(&self, id: &str) -> Result<RawLyrics> {
        let id: u64 = id.parse().map_err(|_| LyricsError::NotFound)?;
        let hit = self.recent.lock().ok().and_then(|c| c.iter().find(|r| r.id == id).cloned());
        let r = match hit {
            Some(r) => r,
            None => self.get(&format!("/api/get/{id}"), &[]).await?,
        };
        parse(&r)
    }
}

fn parse(r: &Record) -> Result<RawLyrics> {
    let mut raw = if r.instrumental {
        RawLyrics { instrumental: true, ..Default::default() }
    } else if let Some(y) = r
        .lyricsfile
        .as_deref()
        .filter(|y| r.has_word_sync && y.len() <= MAX_BYTES)
        .and_then(lyricsfile)
    {
        y
    } else if let Some(s) = r.synced_lyrics.as_deref().filter(|s| !s.trim().is_empty()) {
        formats::parse(s, LyricFormat::Lrc)?
    } else {
        formats::parse(r.plain_lyrics.as_deref().unwrap_or(""), LyricFormat::Plain)
            .map_err(|_| LyricsError::NotFound)?
    };
    raw.origin = LyricOrigin::Lrclib;
    raw.external_id = Some(r.id.to_string());
    raw.title = Some(r.track_name.clone());
    raw.artist = Some(r.artist_name.clone());
    raw.album.clone_from(&r.album_name);
    raw.duration_ms = r.duration.map(|d| (d * 1000.0) as u32);
    Ok(raw)
}

fn scalar(v: &str) -> Option<String> {
    let v = v.trim_end();
    if let Some(s) = v.strip_prefix('\'') {
        return Some(s.strip_suffix('\'')?.replace("''", "'"));
    }
    if v.starts_with('"') {
        return serde_json::from_str(v).ok();
    }
    // Block scalars and anchors are not used for one-line text.
    (!v.starts_with(['|', '>', '&', '*'])).then(|| v.to_string())
}

/// Reads the subset of YAML LRCLIB writes: `lines:` → `- text / start_ms / end_ms / words:`.
/// Returns `None` on anything unexpected, and the caller falls back to the LRC field.
fn lyricsfile(y: &str) -> Option<RawLyrics> {
    let body = &y[y.find("\nlines:")? + 7..];
    let mut lines: Vec<RawLine> = Vec::new();
    let mut base = None;
    for row in body.lines().skip(1).filter(|r| !r.trim().is_empty()) {
        let trimmed = row.trim_start();
        let indent = row.len() - trimmed.len();
        let item = trimmed.strip_prefix("- ");
        if indent == 0 && item.is_none() {
            break;
        }
        let first = *base.get_or_insert(indent);
        // Items at the first indent are lines, deeper ones are words; keys sit two further in.
        let in_word = if item.is_some() { indent > first } else { indent > first + 2 };
        if item.is_some() {
            if in_word {
                lines.last_mut()?.words.push(RawWord::default());
            } else {
                lines.push(RawLine::default());
            }
        }
        let (k, v) = item.unwrap_or(trimmed).split_once(':')?;
        let v = v.trim_start();
        let l = lines.last_mut()?;
        let ms = || v.trim().parse::<f64>().ok().map(|x| x.max(0.0) as u32);
        match (k.trim(), in_word) {
            ("text", false) => l.text = scalar(v)?,
            ("start_ms", false) => l.start_ms = Some(ms()?),
            ("end_ms", false) => l.end_ms = ms(),
            ("text", true) => l.words.last_mut()?.text = scalar(v)?,
            ("start_ms", true) => l.words.last_mut()?.start_ms = ms()?,
            ("end_ms", true) => l.words.last_mut()?.end_ms = ms()?,
            _ => {}
        }
    }
    for l in &mut lines {
        respace(l);
    }
    lines.retain(|l| !l.text.trim().is_empty());
    let mut raw = RawLyrics { lines, ..Default::default() };
    limits::bound(&mut raw).ok()?;
    raw.update_sync();
    raw.fill_ends();
    (!raw.lines.is_empty()).then_some(raw)
}

/// Words come without spaces; take the spacing from the line, and ends from the next word.
fn respace(l: &mut RawLine) {
    let mut rest = l.text.as_str();
    let mut ok = !l.words.is_empty();
    for w in &mut l.words {
        let t = w.text.trim().to_string();
        let Some(p) = rest.find(&t).filter(|&p| rest[..p].trim().is_empty()) else {
            ok = false;
            break;
        };
        let after = &rest[p + t.len()..];
        let sp = after.len() - after.trim_start().len();
        w.text = format!("{}{}", &rest[p..p + t.len()], &after[..sp]);
        rest = &after[sp..];
    }
    if !ok || !rest.is_empty() {
        l.words.clear();
        return;
    }
    let ends: Vec<u32> =
        l.words.iter().skip(1).map(|w| w.start_ms).chain([l.end_ms.unwrap_or(0)]).collect();
    for (w, e) in l.words.iter_mut().zip(ends) {
        if w.end_ms <= w.start_ms {
            w.end_ms = e.max(w.start_ms + 50);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_word_sync_yaml() {
        let y = "version: '1.0'\nmetadata:\n  title: t\nlines:\n- text: 'it''s raining, again'\n  start_ms: 1000\n  end_ms: 3000\n  words:\n  - text: it's\n    start_ms: 1000\n  - text: raining,\n    start_ms: 1500\n  - text: again\n    start_ms: 2200\n- text: \"你好\"\n  start_ms: 4000\n  end_ms: 5000\n  words:\n  - text: 你\n    start_ms: 4000\n  - text: 好\n    start_ms: 4400\nplain: x\n";
        let r = lyricsfile(y).unwrap();
        assert_eq!(
            r.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
            ["it's raining, again", "你好"]
        );
        assert_eq!(
            r.lines[0]
                .words
                .iter()
                .map(|w| (w.text.as_str(), w.start_ms, w.end_ms))
                .collect::<Vec<_>>(),
            [("it's ", 1000, 1500), ("raining, ", 1500, 2200), ("again", 2200, 3000)]
        );
        assert_eq!(r.sync, crate::SyncLevel::Word);
    }
}
