//! Finds the parts and the preview of finished songs again and prints them next to the stored ones.
//! Changes nothing.
//!
//!     cargo run --release -p kara-pipeline --example sections -- <song folder>[=<audio file>] ...
//!
//! A song folder holds song.json, chart.json and f0.json. Needs ffmpeg on the PATH.

use anyhow::Context;
use kara_core::*;
use kara_pipeline::{ANALYSIS_RATE, analyze, sections::sections};
use std::{path::Path, time::Instant};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    for a in std::env::args().skip(1) {
        let (dir, audio) = a.split_once('=').map_or((a.as_str(), None), |(d, f)| (d, Some(f)));
        let dir = Path::new(dir);
        let read = |f: &str| {
            std::fs::read(dir.join(f)).with_context(|| format!("{} in {}", f, dir.display()))
        };
        let (song, chart): (Song, Chart) = (
            serde_json::from_slice(&read("song.json")?)?,
            serde_json::from_slice(&read("chart.json")?)?,
        );
        let f0: Option<F0Track> =
            read("f0.json").ok().and_then(|b| serde_json::from_slice(&b).ok());
        let audio = match audio {
            Some(f) => f.into(),
            None => ["original.flac", "instrumental.flac"]
                .map(|f| dir.join(f))
                .into_iter()
                .find(|f| f.is_file())
                .context("no audio")?,
        };
        let x = kara_ml::native::ffmpeg::decode(
            Path::new("ffmpeg"),
            &audio,
            ANALYSIS_RATE,
            1,
            &kara_ml::TaskCtx::detached(),
        )
        .await?;
        let found = analyze(&x);
        let start = Instant::now();
        let bars =
            if chart.downbeats_ms.is_empty() { &chart.beats_ms } else { &chart.downbeats_ms };
        let (parts, preview) = sections(
            &chart.lines,
            song.duration_ms,
            &found.curve,
            f0.as_ref(),
            bars,
            found.highlight_ms,
        );
        let took = start.elapsed();
        let show = |v: &[Section]| {
            v.iter()
                .map(|s| {
                    format!(
                        "{:?} {:.1}-{:.1}",
                        s.kind,
                        s.start_ms as f32 / 1000.0,
                        s.end_ms as f32 / 1000.0
                    )
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        println!(
            "{} ({:.0} s, found in {took:.0?})",
            dir.file_name().unwrap_or_default().to_string_lossy(),
            song.duration_ms as f32 / 1000.0
        );
        println!(
            "  stored: preview {:.1}; {}",
            song.preview_ms as f32 / 1000.0,
            show(&song.sections)
        );
        println!("  now:    preview {:.1}; {}", preview as f32 / 1000.0, show(&parts));
    }
    Ok(())
}
