use kara_core::{ApiError, ErrorCode, NeededItem, held::Stuck};
use std::io;

pub type Result<T, E = MediaError> = std::result::Result<T, E>;

/// Every failure carries a stable [`ErrorCode`]; the text is for logs only.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct MediaError {
    pub code: ErrorCode,
    pub message: String,
    /// What to download first, with [`ErrorCode::ToolsMissing`].
    pub items: Vec<NeededItem>,
}

impl MediaError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), items: Vec::new() }
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidInput, message)
    }
    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::UnsupportedFormat, message)
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, message)
    }
    pub fn cancelled() -> Self {
        Self::new(ErrorCode::Cancelled, "cancelled")
    }
    pub(crate) fn context(mut self, what: &str) -> Self {
        self.message = format!("{what}: {}", self.message);
        self
    }
}

/// True when an OS or child process message says the disk is full.
pub(crate) fn says_disk_full(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    [
        "no space left on device",
        "[errno 28]",
        "enospc",
        "not enough space on the disk",
        "disk quota exceeded",
        "磁碟空間不足",
        "磁盘空间不足",
    ]
    .iter()
    .any(|n| t.contains(n))
}

impl From<io::Error> for MediaError {
    fn from(e: io::Error) -> Self {
        let code = match e.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => ErrorCode::DiskFull,
            io::ErrorKind::NotFound => ErrorCode::NotFound,
            _ if says_disk_full(&e.to_string()) => ErrorCode::DiskFull,
            _ => ErrorCode::Internal,
        };
        Self::new(code, e.to_string())
    }
}

impl From<Stuck> for MediaError {
    fn from(s: Stuck) -> Self {
        match s {
            Stuck::Cancelled => Self::cancelled(),
            Stuck::Held(e) => Self::new(ErrorCode::FileHeld, e.to_string()),
            Stuck::Io(e) => e.into(),
        }
    }
}

impl From<reqwest::Error> for MediaError {
    fn from(e: reqwest::Error) -> Self {
        let code = match e.status().map(|s| s.as_u16()) {
            Some(429 | 412) => ErrorCode::RateLimited,
            Some(404 | 410) => ErrorCode::NotFound,
            Some(_) => ErrorCode::SourceUnavailable,
            None if e.is_connect() => ErrorCode::Offline,
            None => ErrorCode::SourceUnavailable,
        };
        // The URL may contain a query the user typed; keep it out of logs.
        Self::new(code, e.without_url().to_string())
    }
}

impl From<serde_json::Error> for MediaError {
    fn from(e: serde_json::Error) -> Self {
        Self::internal(format!("json: {e}"))
    }
}

impl From<MediaError> for ApiError {
    fn from(e: MediaError) -> Self {
        ApiError { items: e.items, ..ApiError::new(e.code, e.message) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disk_full_is_recognised() {
        assert_eq!(
            MediaError::from(io::Error::from(io::ErrorKind::StorageFull)).code,
            ErrorCode::DiskFull
        );
        assert!(says_disk_full("av_interleaved_write_frame(): No space left on device"));
        assert!(says_disk_full("ERROR: unable to write data: [Errno 28] No space"));
        assert!(!says_disk_full("HTTP Error 403"));
    }
    #[test]
    fn converts_to_api_error() {
        let api: ApiError = MediaError::new(ErrorCode::RateLimited, "x").into();
        assert!(api.retryable);
    }
}
