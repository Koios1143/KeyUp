//! AMLL TTML database: hand-timed word-synced lyrics, CC0-1.0,
//! <https://github.com/amll-dev/amll-ttml-db>.

use super::{LyricProvider, candidate, http::Http};
use crate::{
    error::{LyricsError, Result},
    formats::{self, LyricFormat},
    rank::{Name, Ranker, TitleKey, name_similarity},
    types::{RawLyrics, SongQuery},
};
use async_trait::async_trait;
use kara_core::{LyricCandidate, LyricOrigin};
use reqwest::{StatusCode, header};
use serde::Deserialize;
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::{sync::Mutex, time::Instant};

const RAW: &str = "https://raw.githubusercontent.com/amll-dev/amll-ttml-db/main";
const TTL: Duration = Duration::from_secs(12 * 3600);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    metadata: Vec<(String, Vec<String>)>,
    raw_lyric_file: String,
}

struct Entry {
    names: Vec<String>,
    keys: Vec<Name>,
    artist: String,
    file: String,
}

struct Index {
    entries: Arc<Vec<Entry>>,
    etag: Option<String>,
    checked: Instant,
}

pub struct Amll {
    http: Http,
    cache: Option<PathBuf>,
    index: Mutex<Option<Index>>,
}

impl Amll {
    /// `cache_dir` keeps the 2 MB index between runs.
    pub fn new(http: Http, cache_dir: Option<PathBuf>) -> Self {
        Self { http, cache: cache_dir, index: Mutex::new(None) }
    }

    fn files(&self) -> Option<(PathBuf, PathBuf)> {
        self.cache.as_ref().map(|d| (d.join("amll-index.jsonl"), d.join("amll-index.etag")))
    }

    async fn entries(&self) -> Result<Arc<Vec<Entry>>> {
        let mut slot = self.index.lock().await;
        if slot.is_none()
            && let Some((data, tag)) = self.files()
            && let (Ok(d), Ok(t)) =
                (tokio::fs::read_to_string(&data).await, tokio::fs::read_to_string(&tag).await)
        {
            let e = parse_index(d).await;
            if !e.is_empty() {
                // Old enough to be revalidated on this call.
                *slot = Some(Index {
                    entries: Arc::new(e),
                    etag: Some(t),
                    checked: Instant::now().checked_sub(TTL).unwrap_or_else(Instant::now),
                });
            }
        }
        if let Some(i) = slot.as_ref()
            && i.checked.elapsed() < TTL
        {
            return Ok(i.entries.clone());
        }
        let mut req = self
            .http
            .client()
            .get(format!("{RAW}/metadata/raw-lyrics-index.jsonl"))
            .timeout(Duration::from_secs(30));
        if let Some(t) = slot.as_ref().and_then(|i| i.etag.as_ref()) {
            req = req.header(header::IF_NONE_MATCH, t);
        }
        match self.http.send(req).await {
            Ok(r) if r.status() == StatusCode::NOT_MODIFIED => {
                if let Some(i) = slot.as_mut() {
                    i.checked = Instant::now();
                }
            }
            Ok(r) => {
                let etag =
                    r.headers().get(header::ETAG).and_then(|v| v.to_str().ok()).map(str::to_string);
                let text = String::from_utf8_lossy(&Http::body(r).await?).into_owned();
                if let (Some((data, tag)), Some(t)) = (self.files(), &etag) {
                    let save = async {
                        if let Some(d) = data.parent() {
                            tokio::fs::create_dir_all(d).await?;
                        }
                        tokio::fs::write(&data, &text).await?;
                        tokio::fs::write(&tag, t).await
                    };
                    if let Err(e) = save.await {
                        tracing::warn!("cannot cache the AMLL index: {e}");
                    }
                }
                let entries = parse_index(text).await;
                if entries.is_empty() {
                    return Err(LyricsError::Protocol("AMLL index is empty".into()));
                }
                *slot = Some(Index { entries: Arc::new(entries), etag, checked: Instant::now() });
            }
            // A stale index is still useful.
            Err(e) if slot.is_some() => tracing::warn!("AMLL index not refreshed: {e}"),
            Err(e) => return Err(e),
        }
        slot.as_ref().map(|i| i.entries.clone()).ok_or(LyricsError::NotFound)
    }
}

async fn parse_index(text: String) -> Vec<Entry> {
    tokio::task::spawn_blocking(move || {
        text.lines()
            .filter_map(|l| serde_json::from_str::<Row>(l).ok())
            .filter_map(|r| {
                let get = |k: &str| {
                    r.metadata.iter().find(|m| m.0 == k).map(|m| m.1.clone()).unwrap_or_default()
                };
                let names = get("musicName");
                (!names.is_empty()).then(|| Entry {
                    keys: names.iter().map(|n| Name::new(n)).collect(),
                    artist: get("artists").join(" / "),
                    names,
                    file: r.raw_lyric_file,
                })
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

fn valid_file(id: &str) -> bool {
    id.strip_suffix(".ttml").is_some_and(|s| {
        !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    })
}

#[async_trait]
impl LyricProvider for Amll {
    fn origin(&self) -> LyricOrigin {
        LyricOrigin::Amll
    }

    async fn search(&self, q: &SongQuery) -> Result<Vec<LyricCandidate>> {
        let entries = self.entries().await?;
        let q = q.clone();
        tokio::task::spawn_blocking(move || {
            let want: Vec<Name> = std::iter::once(&q.title)
                .chain(&q.title_aliases)
                .flat_map(|t| TitleKey::new(t).names)
                .collect();
            let ranker = Ranker::new(&q);
            let mut hits: Vec<(f32, &Entry)> = entries
                .iter()
                .filter(|e| e.keys.iter().any(|k| want.iter().any(|w| name_similarity(w, k) > 0.6)))
                .map(|e| (ranker.score(&e.names[0], &e.names[1..], &e.artist, None), e))
                .filter(|h| h.0 > 0.5)
                .collect();
            hits.sort_by(|a, b| b.0.total_cmp(&a.0));
            hits.into_iter()
                .take(8)
                .map(|(_, e)| {
                    // Show the name that matched.
                    let name = e.names.iter().zip(&e.keys).max_by(|a, b| {
                        let s = |k: &Name| {
                            want.iter().map(|w| name_similarity(w, k)).fold(0.0, f32::max)
                        };
                        s(a.1).total_cmp(&s(b.1))
                    });
                    let mut c = candidate(
                        LyricOrigin::Amll,
                        e.file.clone(),
                        name.map_or(&e.names[0], |n| n.0).clone(),
                        e.artist.clone(),
                        None,
                    );
                    c.has_line_sync = true;
                    c.has_word_sync = true;
                    c
                })
                .collect()
        })
        .await
        .map_err(|e| LyricsError::Protocol(e.to_string()))
    }

    async fn fetch(&self, id: &str) -> Result<RawLyrics> {
        if !valid_file(id) {
            return Err(LyricsError::NotFound);
        }
        let text = self.http.text(self.http.client().get(format!("{RAW}/raw-lyrics/{id}"))).await?;
        let mut raw = formats::parse(&text, LyricFormat::Ttml)?;
        raw.origin = LyricOrigin::Amll;
        raw.external_id = Some(id.to_string());
        Ok(raw)
    }
}
