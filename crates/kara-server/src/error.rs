use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use kara_core::{ApiError, ErrorCode};

/// An error that can be returned directly from a handler.
#[derive(Debug, Clone)]
pub struct AppError(pub ApiError);
pub type ApiResult<T> = Result<T, AppError>;

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self(ApiError::new(code, message))
    }
    pub fn not_found(what: &str) -> Self {
        Self::new(ErrorCode::NotFound, format!("{what} not found"))
    }
    pub fn invalid(m: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidInput, m)
    }
    pub fn unauthorized() -> Self {
        Self::new(ErrorCode::Unauthorized, "login required")
    }
    pub fn forbidden(m: impl Into<String>) -> Self {
        Self::new(ErrorCode::Forbidden, m)
    }
    pub fn conflict(m: impl Into<String>) -> Self {
        Self::new(ErrorCode::Conflict, m)
    }
    pub fn disabled(feature: &str) -> Self {
        Self::new(ErrorCode::FeatureDisabled, format!("{feature} is disabled in settings"))
    }
    pub fn internal(e: impl std::fmt::Display) -> Self {
        // Details go only to the log file, to avoid sending paths and the like to the client.
        tracing::error!("internal error: {e}");
        Self::new(ErrorCode::Internal, "internal error")
    }
    pub fn status(&self) -> StatusCode {
        use ErrorCode::*;
        match self.0.code {
            NotFound | LyricsNotFound | MusicServerGone => StatusCode::NOT_FOUND,
            InvalidInput
            | UnsupportedFormat
            | PinTooShort
            | SkinInvalid
            | SkinNewer
            | SkinCss
            | SkinSound
            | MusicServerLogin
            | MusicServerKind
            | MusicServerCertificate => StatusCode::BAD_REQUEST,
            Unauthorized => StatusCode::UNAUTHORIZED,
            Forbidden | FeatureDisabled | RemovedFromRoom | RoomCodeRequired | ApprovalPending => {
                StatusCode::FORBIDDEN
            }
            Conflict | Cancelled | QueueDuplicate | QueueLimit | QueueFull | QueueLocked
            | SongNotReady | RoomFull | RoomLimit | RoomClosed | BackgroundLimit | SkinLimit
            | SongTooLong => StatusCode::CONFLICT,
            FileTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            RateLimited | TooManyConnections => StatusCode::TOO_MANY_REQUESTS,
            DiskFull | UploadQuota => StatusCode::INSUFFICIENT_STORAGE,
            SourceUnavailable | SourceNeedsLogin | SourceGeoBlocked | SourceToolOutdated
            | MusicServerDenied => StatusCode::BAD_GATEWAY,
            Offline
            | MusicServerOffline
            | GpuOutOfMemory
            | ModelMissing
            | ToolsMissing
            | FileHeld
            | WorkerUnavailable
            | AudioDeviceUnavailable => StatusCode::SERVICE_UNAVAILABLE,
            ModelFailed | Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}
impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        (self.status(), Json(self.0)).into_response()
    }
}
impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
impl std::error::Error for AppError {}
impl From<ApiError> for AppError {
    fn from(e: ApiError) -> Self {
        Self(e)
    }
}
impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        Self::internal(e)
    }
}
impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        Self::internal(e)
    }
}
impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::NotFound => Self::not_found("file"),
            std::io::ErrorKind::StorageFull => Self::new(ErrorCode::DiskFull, "disk full"),
            _ => Self::internal(e),
        }
    }
}
