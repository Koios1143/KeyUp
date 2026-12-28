use kara_core::{ApiError, ErrorCode, LimitHit};
use kara_ml::MlError;

pub type Result<T, E = PipelineError> = std::result::Result<T, E>;

/// Carries the stable code for the interface; the message is for logs.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct PipelineError {
    pub code: ErrorCode,
    pub message: String,
    /** See [`ApiError::limit`]. */
    pub limit: Option<Box<LimitHit>>,
}

impl PipelineError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), limit: None }
    }
    pub fn not_found(what: impl std::fmt::Display) -> Self {
        Self::new(ErrorCode::NotFound, format!("{what} not found"))
    }
    pub fn invalid(m: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidInput, m)
    }
    pub fn internal(m: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, m)
    }
    pub fn cancelled() -> Self {
        Self::new(ErrorCode::Cancelled, "cancelled")
    }
    pub fn is_cancelled(&self) -> bool {
        self.code == ErrorCode::Cancelled
    }
    /// Problems that every later stage would hit as well.
    pub fn is_fatal(&self) -> bool {
        matches!(self.code, ErrorCode::Cancelled | ErrorCode::DiskFull | ErrorCode::Conflict)
    }
}
impl From<PipelineError> for ApiError {
    fn from(e: PipelineError) -> Self {
        ApiError { limit: e.limit, ..ApiError::new(e.code, e.message) }
    }
}
impl From<ApiError> for PipelineError {
    fn from(e: ApiError) -> Self {
        Self { code: e.code, message: e.message, limit: e.limit }
    }
}
impl From<MlError> for PipelineError {
    fn from(e: MlError) -> Self {
        Self::new(e.code(), e.to_string())
    }
}
impl From<serde_json::Error> for PipelineError {
    fn from(e: serde_json::Error) -> Self {
        Self::internal(format!("json: {e}"))
    }
}
impl From<std::io::Error> for PipelineError {
    fn from(e: std::io::Error) -> Self {
        let code = if kara_ml::is_disk_full(&e) {
            ErrorCode::DiskFull
        } else if e.kind() == std::io::ErrorKind::NotFound {
            ErrorCode::NotFound
        } else {
            ErrorCode::Internal
        };
        Self::new(code, e.to_string())
    }
}
