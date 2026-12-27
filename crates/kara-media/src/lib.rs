//! Finds, downloads and decodes the media behind a song.
//!
//! - [`tools`]: yt-dlp, ffmpeg, a JavaScript runtime and uv
//! - [`sources`]: YouTube, Bilibili, other sites and local files
//! - [`decode`], [`picture`]: audio, video and cover files for a song package
//! - [`cache`]: downloads kept between imports
//! - [`title`]: artist and title from a video title

pub mod cache;
pub mod decode;
pub mod error;
pub mod fsx;
mod guard;
pub mod net;
pub mod picture;
pub mod process;
pub mod sources;
pub mod title;
pub mod tools;

pub use cache::MediaCache;
pub use decode::{
    Loudness, VideoOutput, background_video, decode_to_flac, encode_aac, loudness, remux_video,
    waveform,
};
pub use error::{MediaError, Result};
pub use picture::{Cover, dominant_color, make_cover};
pub use sources::{
    FetchOptions, FetchPhase, FetchProgress, FetchedMedia, MediaInfo, MediaSource, ResolveEvent,
    ResolveOptions, Resolved, SourceConfig, Sources,
};
pub use title::{TitleGuess, VersionFlags, parse_title};
pub use tools::{Tool, Tools, ToolsOptions};
