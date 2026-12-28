//! One small query per provider against the real services.
//! `cargo test -p kara-lyrics --test live -- --ignored --nocapture --test-threads 1`
//! Prints counts and flags only, never lyrics.

use kara_core::LyricOrigin;
use kara_lyrics::{LyricsConfig, LyricsService, RawLyrics, SongQuery};

fn describe(raw: &RawLyrics) -> String {
    format!(
        "{} lines, {:?} sync, {} words, translated {}, roman {}, parts {}, background {}, lang {:?}, instrumental {}",
        raw.lines.len(),
        raw.sync,
        raw.lines.iter().map(|l| l.words.len()).sum::<usize>(),
        raw.lines.iter().filter(|l| !l.translations.is_empty()).count(),
        raw.lines
            .iter()
            .filter(|l| l.roman.is_some() || l.words.iter().any(|w| w.roman.is_some()))
            .count(),
        raw.lines.iter().filter(|l| l.part.is_some()).count(),
        raw.lines.iter().filter(|l| l.background).count(),
        raw.lang,
        raw.instrumental,
    )
}

async fn probe(origin: LyricOrigin, title: &str, artist: &str) {
    let s =
        LyricsService::new(LyricsConfig { sources: vec![origin], ..Default::default() }).unwrap();
    let r = s.search_all(&SongQuery::new(title, artist)).await;
    let p = &r.providers[0];
    println!(
        "{origin:?}: {} candidates in {} ms, error {:?}, best rank {:?}",
        p.found,
        p.elapsed_ms,
        p.error,
        r.hits.first().map(|h| h.rank)
    );
    let hit = r.hits.first().expect("a well-known song has a hit");
    assert!(hit.rank > 0.7);
    let raw = s.fetch(&hit.candidate).await.unwrap_or_else(|e| panic!("{origin:?} fetch: {e}"));
    println!("{origin:?}: {}", describe(&raw));
    assert!(raw.lines.len() > 8);
}

#[tokio::test]
#[ignore = "network"]
async fn lrclib() {
    probe(LyricOrigin::Lrclib, "Lemon", "米津玄師").await;
}
#[tokio::test]
#[ignore = "network"]
async fn amll() {
    probe(LyricOrigin::Amll, "Lemon", "米津玄師").await;
}
#[tokio::test]
#[ignore = "network"]
async fn netease() {
    probe(LyricOrigin::Netease, "Lemon", "米津玄師").await;
}
#[tokio::test]
#[ignore = "network"]
async fn qq() {
    probe(LyricOrigin::Qq, "Lemon", "米津玄師").await;
}
#[tokio::test]
#[ignore = "network"]
async fn kugou() {
    probe(LyricOrigin::Kugou, "Lemon", "米津玄師").await;
}
/// The lyric endpoint is separate from search, which is often refused. Id from the AMLL index.
#[tokio::test]
#[ignore = "network"]
async fn qq_by_id() {
    use kara_lyrics::{
        LyricProvider,
        providers::{http::Http, qq::Qq},
    };
    let qq = Qq::new(Http::new(std::time::Duration::from_secs(8)).unwrap());
    let raw = qq.fetch("464890166").await.unwrap_or_else(|e| panic!("qq fetch: {e}"));
    println!("Qq by id: {}", describe(&raw));
    assert!(raw.lines.len() > 8);
}
