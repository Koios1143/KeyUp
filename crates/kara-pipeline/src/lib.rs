//! Import pipeline and song library. See README.md.

pub mod adapters;
mod analysis;
pub mod archive;
mod duet;
mod error;
mod eta;
mod jobs;
mod lang;
mod library;
mod names;
#[doc(hidden)]
pub mod naming;
#[cfg(test)]
mod party_tests;
mod pipeline;
pub mod ports;
mod post;
#[doc(hidden)]
pub mod sections;
mod stages;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
mod turns;
#[cfg(test)]
mod version_tests;

pub use adapters::{MUSIC_SERVERS, Stack};
pub use analysis::{Analysis, RATE as ANALYSIS_RATE, analyze};
pub use error::{PipelineError, Result};
pub use jobs::LyricsChoice;
pub use lang::{LangBy, SongLanguage};
pub use library::{Library, Problem, ProblemKind, StorageStats, new_id, validate_chart};
pub use pipeline::{OnAir, Pipeline, PipelineConfig, PipelineEvent, UploadResolver, uploads_in};
