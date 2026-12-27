//! cargo run -p kara-lyrics --example identify -- asr.json duration_ms
//! Names a song from recognition alone. Prints statistics only, never lyrics.
use kara_lyrics::{HeardSegment, LyricsConfig, LyricsService};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [file, rest @ ..] = a.as_slice() else {
        return Err("usage: identify asr.json [duration_ms]".into());
    };
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(file)?)?;
    let heard: Vec<HeardSegment> = serde_json::from_value(v["segments"].clone())?;
    let ms = rest.first().map(|s| s.parse()).transpose()?;
    let t = std::time::Instant::now();
    let r = LyricsService::new(LyricsConfig::default())?
        .identify(&heard, heard.first().map(|h| h.lang).unwrap_or_default(), ms)
        .await;
    println!("{} phrases, {} ms, errors {:?}", r.phrases, t.elapsed().as_millis(), r.errors);
    for g in &r.guesses {
        println!(
            "{:.2} | {} / {} | {:?} | {:?} ms | {} lines, {:?} | artist uncertain {}",
            g.confidence,
            g.title,
            g.artist,
            g.origin,
            g.duration_ms,
            g.lyrics.lines.len(),
            g.lyrics.sync,
            g.artist_uncertain
        );
    }
    Ok(())
}
