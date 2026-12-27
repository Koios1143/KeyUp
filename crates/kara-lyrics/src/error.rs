use kara_core::{ErrorCode, LyricOrigin};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum LyricsError {
    #[error("network error: {0}")]
    Network(String),
    #[error("request timed out")]
    Timeout,
    #[error("rate limited{}", .0.map(|d| format!(", retry after {} s", d.as_secs())).unwrap_or_default())]
    RateLimited(Option<Duration>),
    /// The provider's circuit breaker is open after repeated failures.
    #[error("{0:?} is temporarily disabled after repeated failures")]
    Unavailable(LyricOrigin),
    #[error("lyrics not found")]
    NotFound,
    /// The endpoint answered, but not in the shape we know. Usually means an unofficial API
    /// changed.
    #[error("unexpected response: {0}")]
    Protocol(String),
    #[error("cannot parse lyrics: {0}")]
    Parse(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("dictionary error: {0}")]
    Dictionary(String),
}

pub type Result<T, E = LyricsError> = std::result::Result<T, E>;

impl LyricsError {
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::Network(_) | Self::Timeout => ErrorCode::Offline,
            Self::RateLimited(_) => ErrorCode::RateLimited,
            Self::Unavailable(_) | Self::Protocol(_) => ErrorCode::SourceUnavailable,
            Self::NotFound => ErrorCode::LyricsNotFound,
            Self::Parse(_) => ErrorCode::InvalidInput,
            Self::Unsupported(_) => ErrorCode::UnsupportedFormat,
            Self::Dictionary(_) => ErrorCode::ModelMissing,
        }
    }
    pub fn retryable(&self) -> bool {
        matches!(
            self,
            Self::Network(_) | Self::Timeout | Self::RateLimited(_) | Self::Unavailable(_)
        )
    }
    /// Whether this failure says something about the provider's health.
    pub(crate) fn counts_against_provider(&self) -> bool {
        matches!(self, Self::Network(_) | Self::Timeout | Self::RateLimited(_) | Self::Protocol(_))
    }
}

impl From<LyricsError> for kara_core::ApiError {
    fn from(e: LyricsError) -> Self {
        Self { retryable: e.retryable(), ..Self::new(e.code(), e.to_string()) }
    }
}

impl From<reqwest::Error> for LyricsError {
    fn from(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            Self::Timeout
        } else if e.is_decode() {
            Self::Protocol(e.without_url().to_string())
        } else {
            // The URL can contain what the user searched for; keep it out of logs.
            Self::Network(e.without_url().to_string())
        }
    }
}
