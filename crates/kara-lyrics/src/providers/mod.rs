//! Where lyrics come from. Every provider works without an account.
//!
//! LRCLIB is an official open API and the AMLL database is CC0. NetEase, QQ Music and Kugou
//! are undocumented public endpoints that can change or disappear at any time; the service
//! treats each as optional.

pub mod amll;
pub mod crypto;
pub mod http;
pub mod kugou;
pub mod lrclib;
pub mod netease;
pub mod qq;

use crate::{
    error::{LyricsError, Result},
    rank::{Ranker, TitleKey},
    types::{RawLyrics, SongQuery},
};
use async_trait::async_trait;
use kara_core::{LyricCandidate, LyricOrigin};

#[async_trait]
pub trait LyricProvider: Send + Sync {
    fn origin(&self) -> LyricOrigin;
    /// Candidates in the provider's own order. An empty list is not an error.
    /// `has_line_sync` / `has_word_sync` are only set when the provider says so before
    /// fetching; `LyricsService::gather` fills in the real values.
    async fn search(&self, query: &SongQuery) -> Result<Vec<LyricCandidate>>;
    /// Songs whose lyrics contain a phrase. `Unsupported` where the source cannot do that
    /// (LRCLIB and AMLL only index names).
    async fn search_text(&self, _phrase: &str) -> Result<Vec<LyricCandidate>> {
        Err(LyricsError::Unsupported("search by lyric text".into()))
    }
    fn searches_text(&self) -> bool {
        false
    }
    /// Lyrics by the id returned from `search`, parsed but not cleaned.
    async fn fetch(&self, external_id: &str) -> Result<RawLyrics>;
}

/// Search phrases from most to least specific.
pub(crate) fn phrases(q: &SongQuery) -> Vec<String> {
    if q.exact {
        return vec![q.title.clone()];
    }
    let key = TitleKey::new(&q.title);
    let mut titles: Vec<String> =
        key.names.first().map(|n| n.display().to_string()).into_iter().collect();
    // The last word may be a remark or part of the name.
    if key.names.first().is_some_and(|n| n.doubtful()) {
        titles.extend(key.names.get(1).map(|n| n.display().to_string()));
    }
    titles.extend(crate::rank::translated(&q.title).map(|t| t.0));
    let mut v: Vec<String> =
        q.artist.iter().flat_map(|a| titles.iter().map(move |t| format!("{t} {a}"))).collect();
    let max = 2 + titles.len();
    v.extend(titles);
    v.extend(q.title_aliases.iter().cloned());
    let mut seen = std::collections::HashSet::new();
    v.retain(|p| seen.insert(p.clone()));
    v.truncate(max);
    v
}

/// Asks with one phrase after another until something that may be the song turns up. Most engines
/// answer a phrase they do not know with songs that have nothing to do with it.
pub(crate) async fn search_phrases<F>(
    q: &SongQuery,
    ask: impl Fn(String) -> F + Send,
) -> Result<Vec<LyricCandidate>>
where
    F: Future<Output = Result<Vec<LyricCandidate>>> + Send,
{
    let rank = Ranker::new(q);
    let mut all: Vec<LyricCandidate> = Vec::new();
    for p in phrases(q) {
        let found = match ask(p).await {
            Ok(v) => v,
            Err(e) if all.is_empty() => return Err(e),
            Err(e) => {
                tracing::debug!("search stopped early: {e}");
                break;
            }
        };
        let good = found.iter().any(|c| rank.score_candidate(c) >= 0.5);
        for c in found {
            if !all.iter().any(|x| x.external_id == c.external_id) {
                all.push(c);
            }
        }
        if good {
            break;
        }
    }
    Ok(all)
}

pub(crate) fn candidate(
    origin: LyricOrigin,
    id: String,
    title: String,
    artist: String,
    duration_ms: Option<u32>,
) -> LyricCandidate {
    LyricCandidate {
        origin,
        external_id: id,
        title,
        artist,
        duration_ms: duration_ms.filter(|&d| d > 0),
        has_line_sync: false,
        has_word_sync: false,
        match_score: None,
        preview: String::new(),
    }
}

/// First lines, for the picker.
pub(crate) fn preview(raw: &RawLyrics) -> String {
    raw.lines
        .iter()
        .filter(|l| !l.background)
        .take(3)
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[tokio::test]
    async fn goes_on_until_the_song_turns_up() {
        let asked = Mutex::new(Vec::new());
        let ask = |p: String| {
            asked.lock().unwrap().push(p.clone());
            async move {
                Ok(match p.as_str() {
                    "Harbour Lights Full Nora Vale" => vec![candidate(
                        LyricOrigin::Qq,
                        "1".into(),
                        "Something Else".into(),
                        "Nobody".into(),
                        None,
                    )],
                    "Harbour Lights Nora Vale" => vec![candidate(
                        LyricOrigin::Qq,
                        "2".into(),
                        "Harbour Lights".into(),
                        "Nora Vale".into(),
                        None,
                    )],
                    _ => panic!("{p}"),
                })
            }
        };
        let v =
            search_phrases(&SongQuery::new("Harbour Lights Full", "Nora Vale"), ask).await.unwrap();
        assert_eq!(v.iter().map(|c| c.external_id.as_str()).collect::<Vec<_>>(), ["1", "2"]);
        assert_eq!(asked.lock().unwrap().len(), 2);
        // An error after some answers keeps them; before that it is the result.
        let ask = |p: String| async move {
            if p.contains("Vale") {
                Ok(vec![candidate(
                    LyricOrigin::Qq,
                    "1".into(),
                    "Something Else".into(),
                    "Nobody".into(),
                    None,
                )])
            } else {
                Err(LyricsError::Timeout)
            }
        };
        assert_eq!(
            search_phrases(&SongQuery::new("Harbour Lights", "Nora Vale"), ask)
                .await
                .unwrap()
                .len(),
            1
        );
        assert!(search_phrases(&SongQuery::new("Harbour Lights", ""), ask).await.is_err());
    }

    #[tokio::test]
    async fn a_keyword_is_searched_for_as_typed_and_nothing_else_is() {
        let asked = Mutex::new(Vec::new());
        let ask = |p: String| {
            asked.lock().unwrap().push(p);
            async { Ok(vec![]) }
        };
        let q = SongQuery {
            exact: true,
            title_aliases: vec!["Alias".into()],
            ..SongQuery::new("【MV】 harbour (Live) feat. someone / x", "")
        };
        assert!(search_phrases(&q, ask).await.unwrap().is_empty());
        assert_eq!(*asked.lock().unwrap(), ["【MV】 harbour (Live) feat. someone / x"]);
    }
}
