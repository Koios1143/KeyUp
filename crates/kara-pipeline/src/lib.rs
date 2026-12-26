//! Import pipeline and song library. See README.md.

pub mod adapters;
mod analysis;
mod duet;
pub mod archive;
mod error;
mod eta;
mod jobs;
mod lang;
#[doc(hidden)]
pub mod naming;
mod library;
mod pipeline;
pub mod ports;
mod names;
mod post;
#[doc(hidden)]
pub mod sections;
mod stages;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod version_tests;
#[cfg(test)]
mod party_tests;
mod turns;

pub use adapters::Stack;
pub use analysis::{Analysis, RATE as ANALYSIS_RATE, analyze};
pub use error::{PipelineError, Result};
pub use jobs::LyricsChoice;
pub use lang::{LangBy, SongLanguage};
pub use library::{Library, Problem, ProblemKind, StorageStats, new_id, validate_chart};
pub use pipeline::{OnAir, Pipeline, PipelineConfig, PipelineEvent, UploadResolver, uploads_in};
