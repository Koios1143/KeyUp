//! Finding, checking and preparing song lyrics.
//!
//! ```no_run
//! # async fn demo(heard: Vec<kara_lyrics::HeardSegment>) -> kara_lyrics::Result<()> {
//! use kara_lyrics::*;
//! let lyrics = LyricsService::new(LyricsConfig::default())?;
//! let query = SongQuery::new("歌名", "歌手").duration(240_000);
//!
//! // By hand: search, let the user pick, fetch.
//! let report = lyrics.search_all(&query).await;
//! if let Some(hit) = report.hits.first() {
//!     let raw = lyrics.fetch(&hit.candidate).await?;
//!     let v = lyrics.verify(&raw, &heard, kara_core::Lang::Zh);
//!     println!("{:?} {}", v.verdict, v.score);
//! }
//!
//! // Import pipeline: fetch the best few, keep the one that matches what was heard.
//! let gathered = lyrics.gather(&query, 6).await;
//! let mut chosen = lyrics.choose(&gathered.lyrics, &heard, kara_core::Lang::Zh, None);
//! lyrics.annotate(&mut chosen.verification.lines, kara_core::Lang::Zh, Some(&chosen.verification.heard));
//! # Ok(()) }
//! ```

pub mod annotate;
pub mod clean;
pub mod error;
pub mod formats;
pub mod identify;
pub mod parts;
pub mod providers;
pub mod rank;
pub mod readings;
pub mod romaji;
pub mod service;
pub mod sung;
pub mod text;
pub mod types;
pub mod verify;

pub use annotate::{AnnotateOptions, MandarinRuby, annotate, annotate_with, convert_script};
pub use error::{LyricsError, Result};
pub use formats::{LyricFormat, export_chart};
pub use identify::{IDENTIFIED, Identified, SongGuess, is_meaningful_name, query_from_file_name};
pub use providers::LyricProvider;
pub use service::{
    Choice, Gathered, LyricsConfig, LyricsService, ProviderReport, RankedCandidate, SearchReport,
};
pub use text::{ChineseScript, detect_language};
pub use types::*;
pub use verify::{
    Cancel, Reason, Verdict, Verification, VerifyOptions, from_heard, verify, verify_with,
};
