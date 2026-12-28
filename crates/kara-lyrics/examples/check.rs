//! cargo run -p kara-lyrics --example check -- asr.json "title" "artist" duration_ms
//! Searches lyrics and checks them against recognition. Prints statistics only, never lyrics.
use kara_lyrics::{HeardSegment, LyricsConfig, LyricsService, SongQuery};

#[tokio::main]
async fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&a[0]).unwrap()).unwrap();
    let heard: Vec<HeardSegment> = serde_json::from_value(v["segments"].clone()).unwrap();
    let ms: u32 = a[3].parse().unwrap();
    let s = LyricsService::new(LyricsConfig::default()).unwrap();
    let g = s.gather(&SongQuery::new(&a[1], &a[2]).duration(ms), 6).await;
    for p in &g.providers {
        println!("{:?}: found {} in {} ms, error {:?}", p.origin, p.found, p.elapsed_ms, p.error);
    }
    let c =
        s.choose(&g.lyrics, &heard, heard.first().map(|h| h.lang).unwrap_or_default(), Some(ms));
    for (i, ((cand, raw), score)) in g.lyrics.iter().zip(&c.scores).enumerate() {
        println!(
            "{i}: {:?} | {} / {} | {:?} ms | {} lines, {:?} | score {score:.3}",
            cand.origin,
            cand.title,
            cand.artist,
            cand.duration_ms,
            raw.lines.len(),
            raw.sync
        );
    }
    println!(
        "picked {:?}, verdict {:?}, {} lines, {} conflicts",
        c.index,
        c.verification.verdict,
        c.verification.lines.len(),
        c.verification.conflicts.len()
    );
    // Optional 5th argument: write the checked lines and the source's own timing for alignment
    // tests.
    if let (Some(out), Some(i)) = (a.get(4), c.index) {
        let raw = &g.lyrics[i].1;
        let src: Vec<_> = raw.lines.iter().map(|l| serde_json::json!({"start_ms": l.start_ms, "end_ms": l.end_ms, "text": l.text,
            "words": l.words.iter().map(|w| serde_json::json!({"text": w.text, "start_ms": w.start_ms, "end_ms": w.end_ms})).collect::<Vec<_>>()})).collect();
        std::fs::write(
            out,
            serde_json::json!({"source": src, "lines": c.verification.lines}).to_string(),
        )
        .unwrap();
    }
}
