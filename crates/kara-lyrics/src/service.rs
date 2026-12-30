//! The crate's front door: searches every provider at once, fetches, and picks the lyrics
//! that match the recording.

use crate::{
    annotate::annotate,
    clean::clean,
    error::{LyricsError, Result},
    formats,
    identify::{Identified, identify},
    parts::detect_parts,
    providers::{
        LyricProvider, amll::Amll, http::Http, kugou::Kugou, lrclib::Lrclib, netease::Netease,
        preview, qq::Qq,
    },
    rank::Ranker,
    text::{detect_language, fold},
    types::{HeardSegment, RawLyrics, SongQuery, SyncLevel},
    verify::{Verdict, Verification, VerifyOptions, verify, verify_with},
};
use futures::future::join_all;
use kara_core::{ApiError, Lang, Line, LyricCandidate, LyricOrigin};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Debug, Clone)]
pub struct LyricsConfig {
    /// Where provider indexes are kept between runs. `None` = memory only.
    pub cache_dir: Option<PathBuf>,
    /// Which online sources to use.
    pub sources: Vec<LyricOrigin>,
    /// Limit for one request; a search tries at most a few in a row.
    pub timeout: Duration,
}

impl Default for LyricsConfig {
    fn default() -> Self {
        Self {
            cache_dir: None,
            sources: vec![
                LyricOrigin::Lrclib,
                LyricOrigin::Amll,
                LyricOrigin::Netease,
                LyricOrigin::Qq,
                LyricOrigin::Kugou,
            ],
            timeout: Duration::from_secs(8),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RankedCandidate {
    pub candidate: LyricCandidate,
    /// 0–1: how well title, artist, version and length fit the query. Not a statement about
    /// the text; that is `match_score`, filled in by [`LyricsService::choose`].
    pub rank: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderReport {
    pub origin: LyricOrigin,
    pub found: usize,
    pub elapsed_ms: u32,
    pub error: Option<ApiError>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SearchReport {
    /// Best first.
    pub hits: Vec<RankedCandidate>,
    pub providers: Vec<ProviderReport>,
}

/// Fetched lyrics with their candidates, ready for [`LyricsService::choose`].
#[derive(Debug, Clone, Default)]
pub struct Gathered {
    pub lyrics: Vec<(LyricCandidate, RawLyrics)>,
    pub providers: Vec<ProviderReport>,
}

#[derive(Debug, Clone)]
pub struct Choice {
    /// Index into the list given to `choose`; `None` when every candidate was rejected and
    /// `verification.lines` come from recognition.
    pub index: Option<usize>,
    pub verification: Verification,
    /// Score of every candidate, same order as the input.
    pub scores: Vec<f32>,
}

/// Stops asking a provider that keeps failing: 3 failures in a row → 1 minute, doubling to 30.
#[derive(Default)]
struct Breaker {
    failures: u32,
    trips: u32,
    open_until: Option<Instant>,
}

impl Breaker {
    fn allow(&self) -> bool {
        self.open_until.is_none_or(|t| Instant::now() >= t)
    }
    fn record(&mut self, r: Result<(), &LyricsError>) {
        match r {
            Err(LyricsError::RateLimited(after)) => {
                self.open_until = Some(
                    Instant::now()
                        + after.unwrap_or(Duration::from_secs(30)).min(Duration::from_secs(3600)),
                );
            }
            Err(e) if e.counts_against_provider() => {
                self.failures += 1;
                if self.failures >= 3 {
                    self.open_until = Some(
                        Instant::now()
                            + Duration::from_secs((60u64 << self.trips.min(5)).min(1800)),
                    );
                    self.trips += 1;
                    // One failed probe after the pause opens it again.
                    self.failures = 2;
                }
            }
            _ => *self = Self::default(),
        }
    }
}

struct Guarded {
    provider: Arc<dyn LyricProvider>,
    breaker: Mutex<Breaker>,
}

impl Guarded {
    async fn run<T>(&self, limit: Duration, f: impl Future<Output = Result<T>>) -> Result<T> {
        let origin = self.provider.origin();
        if !self.breaker.lock().map(|b| b.allow()).unwrap_or(true) {
            return Err(LyricsError::Unavailable(origin));
        }
        let r = tokio::time::timeout(limit, f).await.unwrap_or(Err(LyricsError::Timeout));
        if let Ok(mut b) = self.breaker.lock() {
            b.record(r.as_ref().map(|_| ()));
        }
        if let Err(e) = &r {
            tracing::debug!(?origin, "lyric provider failed: {e}");
        }
        r
    }
}

pub struct LyricsService {
    providers: Vec<Guarded>,
    timeout: Duration,
}

impl LyricsService {
    pub fn new(config: LyricsConfig) -> Result<Self> {
        let http = Http::new(config.timeout)?;
        let mut v: Vec<Arc<dyn LyricProvider>> = Vec::new();
        for o in &config.sources {
            match o {
                LyricOrigin::Lrclib => v.push(Arc::new(Lrclib::new(http.clone()))),
                LyricOrigin::Amll => {
                    v.push(Arc::new(Amll::new(http.clone(), config.cache_dir.clone())))
                }
                LyricOrigin::Netease => v.push(Arc::new(Netease::new(http.clone()))),
                LyricOrigin::Qq => v.push(Arc::new(Qq::new(http.clone()))),
                LyricOrigin::Kugou => v.push(Arc::new(Kugou::new(http.clone()))),
                o => {
                    return Err(LyricsError::Unsupported(format!("{o:?} is not an online source")));
                }
            }
        }
        Ok(Self::with_providers(v, config.timeout))
    }

    pub fn with_providers(providers: Vec<Arc<dyn LyricProvider>>, timeout: Duration) -> Self {
        Self {
            providers: providers
                .into_iter()
                .map(|provider| Guarded { provider, breaker: Mutex::default() })
                .collect(),
            timeout,
        }
    }

    /// Asks every source at the same time. Never fails as a whole: look at `providers` for
    /// what went wrong.
    pub async fn search_all(&self, query: &SongQuery) -> SearchReport {
        self.search_some(query, &[]).await
    }
    /// The same with only these sources; all if there are none.
    pub async fn search_some(&self, query: &SongQuery, only: &[LyricOrigin]) -> SearchReport {
        let ranker = Ranker::new(query);
        let asked = |g: &&Guarded| only.is_empty() || only.contains(&g.provider.origin());
        let results = join_all(self.providers.iter().filter(asked).map(|g| async {
            let t = Instant::now();
            // The AMLL index download is larger than a search.
            let limit = if g.provider.origin() == LyricOrigin::Amll {
                self.timeout * 4
            } else {
                self.timeout * 2
            };
            let r = g.run(limit, g.provider.search(query)).await;
            (g.provider.origin(), t.elapsed().as_millis() as u32, r)
        }))
        .await;
        let mut report = SearchReport::default();
        for (origin, elapsed_ms, r) in results {
            let (found, error) = match r {
                Ok(v) => {
                    let n = v.len();
                    report.hits.extend(v.into_iter().map(|c| RankedCandidate {
                        rank: ranker.score_candidate(&c),
                        candidate: c,
                    }));
                    (n, None)
                }
                Err(e) => (0, Some(e.into())),
            };
            report.providers.push(ProviderReport { origin, found, elapsed_ms, error });
        }
        // Between equals prefer sources that are timed and curated.
        let bonus = |h: &RankedCandidate| match (
            h.candidate.origin,
            h.candidate.has_word_sync,
            h.candidate.has_line_sync,
        ) {
            (LyricOrigin::Amll, ..) => 0.03,
            (_, true, _) => 0.025,
            (LyricOrigin::Netease | LyricOrigin::Qq | LyricOrigin::Kugou, ..) => 0.015,
            (_, _, true) => 0.01,
            _ => 0.0,
        };
        report.hits.sort_by(|a, b| (b.rank + bonus(b)).total_cmp(&(a.rank + bonus(a))));
        report
    }

    /// Lyrics of one candidate, cleaned, with parts detected.
    pub async fn fetch(&self, candidate: &LyricCandidate) -> Result<RawLyrics> {
        let g = self
            .providers
            .iter()
            .find(|g| g.provider.origin() == candidate.origin)
            .ok_or_else(|| {
                LyricsError::Unsupported(format!("source {:?} is not enabled", candidate.origin))
            })?;
        let mut raw = g.run(self.timeout * 2, g.provider.fetch(&candidate.external_id)).await?;
        raw.title.get_or_insert_with(|| candidate.title.clone());
        raw.artist.get_or_insert_with(|| candidate.artist.clone());
        raw.duration_ms = raw.duration_ms.or(candidate.duration_ms);
        finish(&mut raw);
        Ok(raw)
    }

    /// Searches, then fetches up to `limit` promising candidates (at most two per source),
    /// dropping duplicates of the same text.
    pub async fn gather(&self, query: &SongQuery, limit: usize) -> Gathered {
        let report = self.search_all(query).await;
        let mut per: std::collections::HashMap<LyricOrigin, usize> =
            std::collections::HashMap::new();
        let picks: Vec<LyricCandidate> = report
            .hits
            .iter()
            .filter(|h| h.rank >= 0.5)
            .filter(|h| {
                let n = per.entry(h.candidate.origin).or_default();
                *n += 1;
                *n <= 2
            })
            .take(limit)
            .map(|h| h.candidate.clone())
            .collect();
        let fetched = join_all(picks.iter().map(|c| self.fetch(c))).await;
        let mut lyrics: Vec<(LyricCandidate, RawLyrics)> = Vec::new();
        for (mut c, r) in picks.into_iter().zip(fetched) {
            let Ok(raw) = r else { continue };
            if raw.lines.is_empty() && !raw.instrumental {
                continue;
            }
            c.has_line_sync = raw.sync >= SyncLevel::Line;
            c.has_word_sync = raw.sync == SyncLevel::Word;
            c.preview = preview(&raw);
            lyrics.push((c, raw));
        }
        // Same text from several places: keep the finest timing.
        lyrics.sort_by_key(|(_, r)| std::cmp::Reverse(r.sync));
        let mut seen = HashSet::new();
        lyrics.retain(|(_, r)| r.instrumental || seen.insert(fold(&r.plain_text())));
        Gathered { lyrics, providers: report.providers }
    }

    /// Names a song from what was heard, for files without title or tags. Sends three to
    /// five short phrases to the sources that can search inside lyrics, then checks whole
    /// lyrics: only `confidence >= IDENTIFIED` is safe to fill in unasked.
    pub async fn identify(
        &self,
        heard: &[HeardSegment],
        lang: Lang,
        duration_ms: Option<u32>,
    ) -> Identified {
        identify(self, heard, lang, duration_ms).await
    }

    /// Asks every source that can search inside lyrics.
    pub(crate) async fn search_text(
        &self,
        phrase: &str,
    ) -> Vec<(LyricOrigin, Result<Vec<LyricCandidate>>)> {
        join_all(self.providers.iter().filter(|g| g.provider.searches_text()).map(|g| async {
            (g.provider.origin(), g.run(self.timeout, g.provider.search_text(phrase)).await)
        }))
        .await
    }

    /// Lyrics the user typed, pasted or uploaded, in any supported format.
    pub fn from_text(&self, text: &str) -> Result<RawLyrics> {
        user_lyrics(text)
    }

    pub fn verify(&self, raw: &RawLyrics, heard: &[HeardSegment], lang: Lang) -> Verification {
        verify(raw, heard, lang)
    }

    /// Verifies every candidate and returns the best. CPU-bound: a few milliseconds each
    /// for a normal song.
    pub fn choose(
        &self,
        lyrics: &[(LyricCandidate, RawLyrics)],
        heard: &[HeardSegment],
        lang: Lang,
        duration_ms: Option<u32>,
    ) -> Choice {
        choose(lyrics.iter().map(|x| &x.1), heard, lang, duration_ms)
    }

    pub fn annotate(&self, lines: &mut [Line], lang: Lang, heard: Option<&[Option<String>]>) {
        annotate(lines, lang, heard);
    }
}

fn finish(raw: &mut RawLyrics) {
    clean(raw);
    detect_parts(raw);
    raw.update_sync();
    raw.fill_ends();
    if raw.lang.is_none() {
        raw.lang = Some(detect_language(&raw.plain_text()).lang).filter(|&l| l != Lang::Unknown);
    }
}

/// See [`LyricsService::from_text`].
pub fn user_lyrics(text: &str) -> Result<RawLyrics> {
    let mut raw = formats::parse_auto(text)?;
    raw.origin = LyricOrigin::User;
    finish(&mut raw);
    if raw.lines.is_empty() {
        return Err(LyricsError::Parse("no lyric lines found".into()));
    }
    Ok(raw)
}

/// See [`LyricsService::choose`].
pub fn choose<'a>(
    lyrics: impl IntoIterator<Item = &'a RawLyrics>,
    heard: &[HeardSegment],
    lang: Lang,
    duration_ms: Option<u32>,
) -> Choice {
    let opt = VerifyOptions { duration_ms, ..Default::default() };
    let mut best: Option<(f32, usize, Verification)> = None;
    let mut scores = Vec::new();
    for (i, raw) in lyrics.into_iter().enumerate() {
        let v = verify_with(raw, heard, lang, &opt);
        scores.push(v.score);
        if v.verdict == Verdict::Reject {
            continue;
        }
        // Structure first, then text, then how fine the timing is.
        let value = v.score
            + if v.verdict == Verdict::Accept { 0.15 } else { 0.0 }
            + match raw.sync {
                SyncLevel::Word => 0.08,
                SyncLevel::Line => 0.04,
                SyncLevel::None => 0.0,
            }
            + if raw.lines.iter().any(|l| !l.translations.is_empty()) { 0.01 } else { 0.0 };
        if best.as_ref().is_none_or(|b| value > b.0) {
            best = Some((value, i, v));
        }
    }
    match best {
        Some((_, i, v)) => Choice { index: Some(i), verification: v, scores },
        None => Choice {
            index: None,
            verification: verify_with(&RawLyrics::default(), heard, lang, &opt),
            scores,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::RawLine;
    use async_trait::async_trait;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fake {
        origin: LyricOrigin,
        behave: fn() -> Result<Vec<LyricCandidate>>,
        calls: Arc<AtomicUsize>,
        delay: Duration,
    }
    #[async_trait]
    impl LyricProvider for Fake {
        fn origin(&self) -> LyricOrigin {
            self.origin
        }
        async fn search(&self, _: &SongQuery) -> Result<Vec<LyricCandidate>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(self.delay).await;
            (self.behave)()
        }
        async fn fetch(&self, _: &str) -> Result<RawLyrics> {
            Ok(RawLyrics {
                origin: self.origin,
                lines: vec![
                    RawLine::text("作詞：某人"),
                    RawLine::text("男：風吹過山谷"),
                    RawLine::text("女：雨落在屋簷"),
                ],
                ..Default::default()
            })
        }
    }
    fn fake(
        origin: LyricOrigin,
        delay: u64,
        behave: fn() -> Result<Vec<LyricCandidate>>,
    ) -> (Arc<dyn LyricProvider>, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        (
            Arc::new(Fake {
                origin,
                behave,
                calls: calls.clone(),
                delay: Duration::from_millis(delay),
            }),
            calls,
        )
    }
    fn hit(o: LyricOrigin, title: &str) -> LyricCandidate {
        crate::providers::candidate(o, "1".into(), title.into(), "某歌手".into(), Some(200_000))
    }

    #[tokio::test(start_paused = true)]
    async fn slow_and_broken_sources_do_not_block() {
        let (a, _) = fake(LyricOrigin::Lrclib, 0, || {
            Ok(vec![hit(LyricOrigin::Lrclib, "別的歌"), hit(LyricOrigin::Lrclib, "山谷的風")])
        });
        let (b, _) = fake(LyricOrigin::Kugou, 600_000, || Ok(vec![]));
        let (c, calls) = fake(LyricOrigin::Qq, 0, || Err(LyricsError::Protocol("changed".into())));
        let s = LyricsService::with_providers(vec![a, b, c], Duration::from_millis(500));
        let q = SongQuery::new("山谷的風", "某歌手").duration(200_000);
        let r = s.search_all(&q).await;
        assert_eq!(r.hits[0].candidate.title, "山谷的風");
        assert!(r.providers[1].error.is_some() && r.providers[2].error.is_some());
        for _ in 0..5 {
            s.search_all(&q).await;
        }
        assert_eq!(calls.load(Ordering::SeqCst), 3, "breaker opens after three failures");
        let g = s.gather(&q, 4).await;
        assert_eq!(g.lyrics.len(), 1);
        assert_eq!(
            g.lyrics[0].1.lines.iter().map(|l| l.part).collect::<Vec<_>>(),
            [Some(kara_core::Part::A), Some(kara_core::Part::B)]
        );
    }
    #[test]
    fn breaker_respects_retry_after() {
        let mut b = Breaker::default();
        b.record(Err(&LyricsError::RateLimited(Some(Duration::from_secs(120)))));
        assert!(!b.allow());
        assert!(b.open_until.unwrap() > Instant::now() + Duration::from_secs(100));
    }
    #[test]
    fn user_text() {
        let r = user_lyrics("[00:01.00]男：你好\n[00:03.00]女：再見").unwrap();
        assert_eq!((r.origin, r.sync, r.lines.len()), (LyricOrigin::User, SyncLevel::Line, 2));
        assert!(user_lyrics("  \n ").is_err());
    }
}
